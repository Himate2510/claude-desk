//! Spawns `claude -p` and bridges its NDJSON stream to the frontend + SQLite.

use crate::types::*;
use crate::{claude, db, AppState};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

struct Ctx {
    run_id: String,
    cwd: String,
    session_id: String,
    /// In-flight messages (api_message_id -> row), finalized on `message_stop`.
    pending: HashMap<String, TurnRow>,
    done: HashSet<String>,
}

pub async fn start(app: AppHandle, req: RunRequest) -> Result<String, String> {
    let state = app.state::<AppState>();
    {
        let g = state.run_pid.lock().unwrap();
        if g.is_some() {
            return Err("A generation is already running".into());
        }
    }
    let mut cmd = claude::command();
    cmd.args(["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--forward-subagent-text"]);
    if let Some(s) = req.session_id.as_deref().filter(|s| !s.is_empty()) {
        cmd.args(["--resume", s]);
    }
    if let Some(m) = req.model.as_deref().filter(|m| !m.is_empty() && *m != "default") {
        cmd.args(["--model", m]);
    }
    if let Some(m) = req.permission_mode.as_deref().filter(|m| !m.is_empty() && *m != "default") {
        cmd.args(["--permission-mode", m]);
    }
    if !req.cwd.is_empty() {
        cmd.current_dir(&req.cwd);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("failed to start `claude`: {e}"))?;
    let pid = child.id();
    *state.run_pid.lock().unwrap() = pid;

    let run_id = format!("run-{}", chrono::Utc::now().timestamp_millis());
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let stderr = child.stderr.take().ok_or("no stderr")?;

    // Prompt goes via stdin so arbitrary text never hits argv parsing.
    let prompt = req.prompt.clone();
    tauri::async_runtime::spawn(async move {
        let _ = stdin.write_all(prompt.as_bytes()).await;
        let _ = stdin.shutdown().await;
    });
    let err_task = tauri::async_runtime::spawn(async move {
        let mut buf = String::new();
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(l)) = lines.next_line().await {
            if buf.len() < 8192 {
                buf.push_str(&l);
                buf.push('\n');
            }
        }
        buf
    });

    let rid = run_id.clone();
    let app2 = app.clone();
    let title: String = req.prompt.chars().take(120).collect::<String>().replace('\n', " ");
    tauri::async_runtime::spawn(async move {
        let mut ctx = Ctx {
            run_id: rid.clone(),
            cwd: req.cwd.clone(),
            session_id: req.session_id.clone().unwrap_or_default(),
            pending: HashMap::new(),
            done: HashSet::new(),
        };
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                handle(&app2, &mut ctx, &v, &title);
            }
        }
        let code = child.wait().await.ok().and_then(|s| s.code());
        let stderr = err_task.await.unwrap_or_default();
        *app2.state::<AppState>().run_pid.lock().unwrap() = None;
        let _ = app2.emit("claude-done", json!({ "runId": rid, "code": code, "stderr": stderr, "sessionId": ctx.session_id }));
        // Pick up the freshly written transcript.
        crate::rescan(app2.clone());
    });
    Ok(run_id)
}

/// Sends SIGINT (Ctrl-C) to the running CLI; escalates to SIGKILL after 5 s.
pub fn stop(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let Some(pid) = *state.run_pid.lock().unwrap() else { return false };
    signal(pid, false);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        if *app.state::<AppState>().run_pid.lock().unwrap() == Some(pid) {
            signal(pid, true);
        }
    });
    true
}

#[cfg(unix)]
fn signal(pid: u32, force: bool) {
    // SAFETY: plain kill(2) on a pid we spawned.
    unsafe { libc::kill(pid as i32, if force { libc::SIGKILL } else { libc::SIGINT }) };
}

#[cfg(not(unix))]
fn signal(pid: u32, _force: bool) {
    // No SIGINT equivalent for a console-less child on Windows: terminate the tree.
    let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).status();
}

fn handle(app: &AppHandle, ctx: &mut Ctx, v: &Value, prompt_title: &str) {
    let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
    let parent = v.get("parent_tool_use_id").and_then(Value::as_str).map(str::to_owned);
    let _ = app.emit("claude-event", json!({ "runId": ctx.run_id, "event": v }));
    let state = app.state::<AppState>();

    match ty {
        "system" if v.get("subtype").and_then(Value::as_str) == Some("init") => {
            if let Ok(info) = serde_json::from_value::<InitInfo>(v.clone()) {
                ctx.session_id = info.session_id.clone();
                if !info.cwd.is_empty() {
                    ctx.cwd = info.cwd.clone();
                }
                let now = db::now_rfc3339();
                if let Ok(conn) = state.db.lock() {
                    let _ = db::upsert_session(&conn, &info.session_id, &ctx.cwd, prompt_title, None, &now, &now, "app");
                }
                let _ = app.emit("claude-init", &info);
            }
        }
        "stream_event" => {
            let Some(ev) = v.get("event") else { return };
            let mid = v.get("api_message_id").and_then(Value::as_str)
                .or_else(|| ev.pointer("/message/id").and_then(Value::as_str))
                .unwrap_or("").to_string();
            if mid.is_empty() { return; }
            match ev.get("type").and_then(Value::as_str) {
                Some("message_start") => {
                    let usage: Usage = ev.pointer("/message/usage").and_then(|u| serde_json::from_value(u.clone()).ok()).unwrap_or_default();
                    ctx.pending.insert(mid.clone(), TurnRow {
                        session_id: ctx.session_id.clone(), msg_id: mid,
                        project: ctx.cwd.clone(),
                        model: ev.pointer("/message/model").and_then(Value::as_str).unwrap_or("").to_string(),
                        ts: db::now_rfc3339(), tokens: Tokens::from(&usage), is_sub: parent.is_some(), source: "live",
                    });
                }
                Some("message_delta") => {
                    // message_delta carries the final cumulative usage for the message.
                    if let (Some(row), Some(u)) = (ctx.pending.get_mut(&mid), ev.get("usage")) {
                        let usage: Usage = serde_json::from_value(u.clone()).unwrap_or_default();
                        let t = Tokens::from(&usage);
                        row.tokens = Tokens {
                            input: row.tokens.input.max(t.input), output: row.tokens.output.max(t.output),
                            cache_read: row.tokens.cache_read.max(t.cache_read), cache_write: row.tokens.cache_write.max(t.cache_write),
                        };
                        let row = row.clone();
                        persist(app, ctx, &row);
                    }
                }
                Some("message_stop") => {
                    if let Some(row) = ctx.pending.remove(&mid) {
                        persist(app, ctx, &row);
                        ctx.done.insert(mid);
                    }
                }
                _ => {}
            }
        }
        "assistant" => {
            let Some(msg) = v.get("message") else { return };
            let Some(mid) = msg.get("id").and_then(Value::as_str) else { return };
            // The streamed message_delta is authoritative; `assistant` snapshots can be stale.
            if ctx.pending.contains_key(mid) || ctx.done.contains(mid) { return; }
            let usage: Usage = msg.get("usage").and_then(|u| serde_json::from_value(u.clone()).ok()).unwrap_or_default();
            let row = TurnRow {
                session_id: ctx.session_id.clone(), msg_id: mid.to_string(), project: ctx.cwd.clone(),
                model: msg.get("model").and_then(Value::as_str).unwrap_or("").to_string(),
                ts: db::now_rfc3339(), tokens: Tokens::from(&usage), is_sub: parent.is_some(), source: "live",
            };
            persist(app, ctx, &row);
            ctx.done.insert(mid.to_string());
        }
        "result" => {
            let Ok(r) = serde_json::from_value::<ResultInfo>(v.clone()) else { return };
            if !r.session_id.is_empty() { ctx.session_id = r.session_id.clone(); }
            if let Ok(conn) = state.db.lock() {
                let _ = db::insert_result(&conn, &r, &ctx.cwd);
            }
            let _ = app.emit("claude-result", ResultPayload {
                run_id: ctx.run_id.clone(), session_id: r.session_id.clone(), subtype: r.subtype.clone(),
                is_error: r.is_error, result: r.result.clone(), duration_ms: r.duration_ms,
                duration_api_ms: r.duration_api_ms, num_turns: r.num_turns, total_cost_usd: r.total_cost_usd,
                stop_reason: r.stop_reason.clone(), tokens: Tokens::from(&r.usage),
                model_usage: r.model_usage.clone(), permission_denials: r.permission_denials.clone(),
            });
            let _ = app.emit("usage-updated", json!({ "sessionId": r.session_id }));
        }
        _ => {}
    }
}

fn persist(app: &AppHandle, ctx: &Ctx, row: &TurnRow) {
    if ctx.session_id.is_empty() { return; }
    let mut row = row.clone();
    row.session_id = ctx.session_id.clone();
    if let Ok(conn) = app.state::<AppState>().db.lock() {
        let _ = db::upsert_turn(&conn, &row);
    }
    let _ = app.emit("claude-turn", json!({
        "sessionId": row.session_id, "msgId": row.msg_id, "model": row.model,
        "tokens": row.tokens, "sub": row.is_sub,
    }));
    let _ = app.emit("usage-updated", json!({ "sessionId": row.session_id }));
}
