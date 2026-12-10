mod claude;
mod db;
mod runner;
mod scanner;
mod types;

use rusqlite::Connection;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use types::{AuthStatus, RunRequest};

pub struct AppState {
    pub db: Mutex<Connection>,
    pub db_path: PathBuf,
    pub run_pid: Mutex<Option<u32>>,
    pub login: claude::LoginState,
    scanning: Mutex<bool>,
}

/// Incremental background scan; safe to call repeatedly (coalesced).
pub fn rescan(app: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        {
            let mut g = state.scanning.lock().unwrap();
            if *g { return; }
            *g = true;
        }
        let _ = app.emit("scan-status", serde_json::json!({ "scanning": true }));
        let mut parsed = 0;
        if let Ok(mut conn) = db::open(&state.db_path) {
            parsed = scanner::scan(&mut conn);
        }
        *state.scanning.lock().unwrap() = false;
        let _ = app.emit("scan-status", serde_json::json!({ "scanning": false, "parsed": parsed }));
        let _ = app.emit("usage-updated", serde_json::json!({ "sessionId": null }));
    });
}

#[tauri::command]
async fn check_auth() -> AuthStatus {
    claude::auth_status().await
}

#[tauri::command]
async fn start_login(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    claude::login(app, &state.login).await
}

#[tauri::command]
async fn send_prompt(app: AppHandle, req: RunRequest) -> Result<String, String> {
    runner::start(app, req).await
}

#[tauri::command]
fn stop_generation(app: AppHandle) -> bool {
    runner::stop(&app)
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder().map(|p| p.to_string()))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
fn home_dir() -> String {
    claude::home_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
}

#[tauri::command]
fn usage_summary(state: State<'_, AppState>) -> Value {
    db::usage_summary(&state.db.lock().unwrap())
}

#[tauri::command]
fn session_stats(state: State<'_, AppState>, session_id: String) -> Value {
    db::session_stats(&state.db.lock().unwrap(), &session_id)
}

#[tauri::command]
fn list_sessions(state: State<'_, AppState>, project: Option<String>, query: Option<String>) -> Vec<Value> {
    db::list_sessions(&state.db.lock().unwrap(), project.as_deref().filter(|p| !p.is_empty()), query.as_deref().unwrap_or(""))
}

#[tauri::command]
fn load_session(state: State<'_, AppState>, session_id: String) -> Value {
    let conn = state.db.lock().unwrap();
    let messages = db::session_path(&conn, &session_id).map(|p| scanner::load_messages(&p)).unwrap_or_default();
    serde_json::json!({ "project": db::session_project(&conn, &session_id), "messages": messages })
}

#[tauri::command]
fn rescan_history(app: AppHandle) {
    rescan(app);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db_path = dir.join("usage.sqlite");
            let conn = db::open(&db_path)?;
            app.manage(AppState {
                db: Mutex::new(conn),
                db_path,
                run_pid: Mutex::new(None),
                login: claude::LoginState::default(),
                scanning: Mutex::new(false),
            });
            rescan(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            check_auth, start_login, send_prompt, stop_generation, pick_folder, home_dir,
            usage_summary, session_stats, list_sessions, load_session, rescan_history
        ])
        .run(tauri::generate_context!())
        .expect("error while running Claude Desk");
}
