//! Everything that touches the `claude` binary outside of a prompt run:
//! command construction (OAuth-only environment), auth status and login.

use crate::types::AuthStatus;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

/// Env vars that would switch the CLI to pay-as-you-go API billing / gateways.
const FORBIDDEN_ENV: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "CLAUDE_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
];

/// Single choke point for every `claude` child process: API-key env vars are
/// always stripped so the CLI can only use the OAuth subscription login.
pub fn command() -> Command {
    let mut cmd = Command::new("claude");
    for k in FORBIDDEN_ENV {
        cmd.env_remove(k);
    }
    cmd.kill_on_drop(true);
    cmd
}

pub fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(Into::into)
}

pub fn claude_dir() -> Option<std::path::PathBuf> {
    home_dir().map(|h| h.join(".claude"))
}

fn str_field(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_str()))
        .map(str::to_owned)
}

/// Runs `claude auth status` and interprets the JSON. Only OAuth logins count
/// as authenticated; an API-key login is reported as not OK.
pub async fn auth_status() -> AuthStatus {
    let out = tokio::time::timeout(Duration::from_secs(20), command().args(["auth", "status"]).output()).await;
    let out = match out {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return failed(format!("cannot run `claude`: {e} (is the CLI installed and on PATH?)")),
        Err(_) => return failed("`claude auth status` timed out".into()),
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if let Ok(v) = serde_json::from_str::<Value>(text.trim()) {
        let logged_in = v.get("loggedIn").and_then(Value::as_bool).unwrap_or(false);
        let method = str_field(&v, &["authMethod"]).unwrap_or_default();
        let m = method.to_lowercase();
        let oauth = logged_in && (m.contains("oauth") || m.contains("claude") || m.contains("subscription") || m.contains("login"));
        let detail = if !logged_in {
            "Not signed in".to_string()
        } else if !oauth {
            format!("Signed in via '{method}', which is not a Claude Pro OAuth login")
        } else {
            "Signed in with Claude OAuth".to_string()
        };
        return AuthStatus {
            logged_in,
            oauth,
            auth_method: method,
            email: str_field(&v, &["email", "account", "userEmail"]),
            subscription: str_field(&v, &["subscriptionType", "subscription", "plan"]),
            detail,
        };
    }
    // Non-JSON output: fall back to the credentials file.
    let has_creds = claude_dir()
        .map(|d| d.join(".credentials.json").is_file())
        .unwrap_or(false);
    AuthStatus {
        logged_in: has_creds,
        oauth: has_creds,
        auth_method: if has_creds { "credentials-file".into() } else { String::new() },
        email: None,
        subscription: None,
        detail: if has_creds { "Credentials file present".into() } else { "Not signed in".into() },
    }
}

fn failed(detail: String) -> AuthStatus {
    AuthStatus {
        logged_in: false,
        oauth: false,
        auth_method: String::new(),
        email: None,
        subscription: None,
        detail,
    }
}

#[derive(Default)]
pub struct LoginState(pub Mutex<Option<u32>>);

/// Starts `claude auth login` (opens the official browser OAuth flow), relays its
/// output to the UI, and polls `claude auth status` until sign-in completes.
pub async fn login(app: AppHandle, state: &LoginState) -> Result<(), String> {
    if state.0.lock().unwrap().is_some() {
        return Err("A login is already in progress".into());
    }
    let mut child: Child = command()
        .args(["auth", "login"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to start `claude auth login`: {e}"))?;
    *state.0.lock().unwrap() = child.id();

    for (stream, name) in [
        (child.stdout.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), "stdout"),
        (child.stderr.take().map(|s| Box::new(s) as Box<dyn tokio::io::AsyncRead + Unpin + Send>), "stderr"),
    ] {
        if let Some(s) = stream {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let mut lines = BufReader::new(s).lines();
                while let Ok(Some(l)) = lines.next_line().await {
                    let _ = app.emit("auth-login-output", serde_json::json!({ "stream": name, "line": l }));
                }
            });
        }
    }

    let app2 = app.clone();
    tauri::async_runtime::spawn(async move {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(300);
        let mut done = false;
        while tokio::time::Instant::now() < deadline {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(2)) => {
                    let st = auth_status().await;
                    if st.logged_in && st.oauth {
                        let _ = app2.emit("auth-changed", &st);
                        done = true;
                        break;
                    }
                }
                exit = child.wait() => {
                    // CLI exited: do a final status check either way.
                    let _ = exit;
                    let st = auth_status().await;
                    let _ = app2.emit("auth-changed", &st);
                    done = true;
                    break;
                }
            }
        }
        if !done {
            let st = auth_status().await;
            let _ = app2.emit("auth-changed", &st);
        }
        let _ = child.start_kill();
        let _ = child.wait().await;
        let state = app2.state::<crate::AppState>();
        *state.login.0.lock().unwrap() = None;
        let _ = app2.emit("auth-login-finished", ());
    });
    Ok(())
}
