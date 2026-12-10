//! Background scan of `~/.claude/projects/**/*.jsonl` into the SQLite cache.

use crate::{claude, db, types::{Tokens, TurnRow}};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
}

fn first_text(msg: &Value) -> Option<String> {
    let c = msg.get("content")?;
    let t = match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().find_map(|b| (b.get("type")?.as_str()? == "text").then(|| b.get("text")?.as_str().map(str::to_owned)).flatten())?,
        _ => return None,
    };
    let t = t.trim();
    if t.is_empty() || t.starts_with('<') {
        return None;
    }
    Some(t.chars().take(120).collect::<String>().replace('\n', " "))
}

/// Returns how many files were (re)parsed.
pub fn scan(conn: &mut Connection) -> usize {
    let Some(root) = claude::claude_dir().map(|d| d.join("projects")) else { return 0 };
    let mut files = Vec::new();
    collect(&root, &mut files);
    let mut parsed = 0;
    for path in files {
        let Ok(meta) = fs::metadata(&path) else { continue };
        let mtime = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        let size = meta.len() as i64;
        let key = path.to_string_lossy().to_string();
        let known: Option<(i64, i64)> = conn
            .query_row("SELECT mtime,size FROM files WHERE path=?1", [&key], |r| Ok((r.get(0)?, r.get(1)?)))
            .ok();
        if known == Some((mtime, size)) {
            continue;
        }
        if scan_file(conn, &path, &root).is_ok() {
            let _ = conn.execute("INSERT OR REPLACE INTO files(path,mtime,size) VALUES(?1,?2,?3)", params![key, mtime, size]);
            parsed += 1;
        }
    }
    parsed
}

fn scan_file(conn: &mut Connection, path: &Path, root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    // Main transcript lives directly in <project-dir>/<session>.jsonl; anything deeper is a subagent log.
    let is_main = path.parent().and_then(|p| p.parent()) == Some(root);
    let dir_name = path.strip_prefix(root).ok().and_then(|p| p.components().next()).map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();

    let reader = BufReader::new(fs::File::open(path)?);
    let mut cwd = String::new();
    let mut title = String::new();
    let (mut first_ts, mut last_ts) = (String::new(), String::new());
    let mut session_id = if is_main { stem.clone() } else { String::new() };
    let mut turns: HashMap<(String, String), TurnRow> = HashMap::new();

    for line in reader.lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if session_id.is_empty() {
            if let Some(s) = v.get("sessionId").and_then(Value::as_str) {
                session_id = s.to_string();
            }
        }
        if cwd.is_empty() {
            if let Some(c) = v.get("cwd").and_then(Value::as_str).or_else(|| v.pointer("/attachment/snapshot/workingDirectory").and_then(Value::as_str)) {
                cwd = c.to_string();
            }
        }
        let ts = v.get("timestamp").and_then(Value::as_str).unwrap_or("");
        if !ts.is_empty() {
            if first_ts.is_empty() { first_ts = ts.to_string(); }
            last_ts = ts.to_string();
        }
        let sidechain = v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false);
        match v.get("type").and_then(Value::as_str) {
            Some("user") if title.is_empty() && !sidechain && !v.get("isMeta").and_then(Value::as_bool).unwrap_or(false) => {
                if let Some(t) = v.get("message").and_then(first_text) { title = t; }
            }
            Some("assistant") => {
                let Some(msg) = v.get("message") else { continue };
                let (Some(id), Some(u)) = (msg.get("id").and_then(Value::as_str), msg.get("usage")) else { continue };
                let usage: crate::types::Usage = serde_json::from_value(u.clone()).unwrap_or_default();
                let sid = v.get("sessionId").and_then(Value::as_str).unwrap_or(&session_id).to_string();
                let row = turns.entry((sid.clone(), id.to_string())).or_default();
                let t = Tokens::from(&usage);
                row.session_id = sid;
                row.msg_id = id.to_string();
                row.model = msg.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                if row.ts.is_empty() { row.ts = ts.to_string(); }
                row.is_sub = sidechain || !is_main;
                row.source = "scan";
                row.tokens = Tokens {
                    input: row.tokens.input.max(t.input), output: row.tokens.output.max(t.output),
                    cache_read: row.tokens.cache_read.max(t.cache_read), cache_write: row.tokens.cache_write.max(t.cache_write),
                };
            }
            _ => {}
        }
    }
    if cwd.is_empty() {
        cwd = dir_name.replace('-', "/");
    }
    let tx = conn.transaction()?;
    for (_, mut t) in turns {
        t.project = cwd.clone();
        if t.model.starts_with('<') { continue; } // synthetic placeholder messages
        db::upsert_turn(&tx, &t)?;
    }
    if is_main && !session_id.is_empty() {
        db::upsert_session(&tx, &session_id, &cwd, &title, Some(&path.to_string_lossy()), &first_ts, &last_ts, "")?;
    }
    tx.commit()?;
    Ok(())
}

/// Parsed, display-ready messages of a stored session (for `--resume` history).
pub fn load_messages(path: &str) -> Vec<Value> {
    let Ok(f) = fs::File::open(path) else { return vec![] };
    BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str::<Value>(&l).ok())
        .filter(|v| matches!(v.get("type").and_then(Value::as_str), Some("user" | "assistant")))
        .filter(|v| !v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false) && !v.get("isMeta").and_then(Value::as_bool).unwrap_or(false))
        .map(|v| serde_json::json!({ "type": v["type"], "message": v["message"], "uuid": v["uuid"] }))
        .collect()
}
