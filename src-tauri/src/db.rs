//! SQLite cache of per-message token usage, sessions and run results.

use crate::types::{ResultInfo, TurnRow};
use chrono::{DateTime, Local};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         CREATE TABLE IF NOT EXISTS turns(
            session_id TEXT NOT NULL, msg_id TEXT NOT NULL,
            project TEXT NOT NULL DEFAULT '', model TEXT NOT NULL DEFAULT '',
            ts TEXT NOT NULL DEFAULT '', day TEXT NOT NULL DEFAULT '',
            input INTEGER NOT NULL DEFAULT 0, output INTEGER NOT NULL DEFAULT 0,
            cache_read INTEGER NOT NULL DEFAULT 0, cache_write INTEGER NOT NULL DEFAULT 0,
            is_sub INTEGER NOT NULL DEFAULT 0, source TEXT NOT NULL DEFAULT '',
            PRIMARY KEY(session_id, msg_id));
         CREATE INDEX IF NOT EXISTS turns_day ON turns(day);
         CREATE INDEX IF NOT EXISTS turns_project ON turns(project);
         CREATE TABLE IF NOT EXISTS sessions(
            session_id TEXT PRIMARY KEY, project TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL DEFAULT '', path TEXT, first_ts TEXT NOT NULL DEFAULT '',
            last_ts TEXT NOT NULL DEFAULT '');
         CREATE TABLE IF NOT EXISTS results(
            id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL, ts TEXT NOT NULL,
            day TEXT NOT NULL, project TEXT NOT NULL DEFAULT '', duration_ms INTEGER, duration_api_ms INTEGER,
            num_turns INTEGER, total_cost_usd REAL);
         CREATE TABLE IF NOT EXISTS model_usage(
            result_id INTEGER NOT NULL, session_id TEXT NOT NULL, model TEXT NOT NULL,
            input INTEGER, output INTEGER, cache_read INTEGER, cache_write INTEGER, cost_usd REAL);
         CREATE INDEX IF NOT EXISTS model_usage_session ON model_usage(session_id);
         CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, mtime INTEGER, size INTEGER);",
    )?;
    // Migration: remember which sessions were created by this app.
    let has_origin = conn
        .prepare("SELECT 1 FROM pragma_table_info('sessions') WHERE name='origin'")?
        .exists([])?;
    if !has_origin {
        conn.execute("ALTER TABLE sessions ADD COLUMN origin TEXT NOT NULL DEFAULT ''", [])?;
    }
    Ok(conn)
}

pub fn local_day(ts: &str) -> String {
    DateTime::parse_from_rfc3339(ts)
        .map(|d| d.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|_| ts.chars().take(10).collect())
}

pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Idempotent upsert; keeps the max of each counter so the stale `assistant`
/// snapshot or a re-scan can never lower an exact value.
pub fn upsert_turn(conn: &Connection, t: &TurnRow) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO turns(session_id,msg_id,project,model,ts,day,input,output,cache_read,cache_write,is_sub,source)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
         ON CONFLICT(session_id,msg_id) DO UPDATE SET
           input=MAX(input,excluded.input), output=MAX(output,excluded.output),
           cache_read=MAX(cache_read,excluded.cache_read), cache_write=MAX(cache_write,excluded.cache_write),
           model=CASE WHEN excluded.model<>'' THEN excluded.model ELSE model END,
           project=CASE WHEN excluded.project<>'' THEN excluded.project ELSE project END,
           ts=CASE WHEN ts='' THEN excluded.ts ELSE ts END,
           day=CASE WHEN day='' THEN excluded.day ELSE day END,
           is_sub=MAX(is_sub,excluded.is_sub)",
        params![
            t.session_id, t.msg_id, t.project, t.model, t.ts, local_day(&t.ts),
            t.tokens.input as i64, t.tokens.output as i64, t.tokens.cache_read as i64,
            t.tokens.cache_write as i64, t.is_sub as i64, t.source
        ],
    )?;
    Ok(())
}

/// `origin` is "app" for sessions started from Claude Desk, "" for transcripts found by the scanner.
#[allow(clippy::too_many_arguments)]
pub fn upsert_session(conn: &Connection, id: &str, project: &str, title: &str, path: Option<&str>, first_ts: &str, last_ts: &str, origin: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sessions(session_id,project,title,path,first_ts,last_ts,origin) VALUES(?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(session_id) DO UPDATE SET
           project=CASE WHEN excluded.project<>'' THEN excluded.project ELSE project END,
           title=CASE WHEN title='' THEN excluded.title ELSE title END,
           path=COALESCE(excluded.path,path),
           origin=CASE WHEN excluded.origin<>'' THEN excluded.origin ELSE origin END,
           first_ts=CASE WHEN first_ts='' OR (excluded.first_ts<>'' AND excluded.first_ts<first_ts) THEN excluded.first_ts ELSE first_ts END,
           last_ts=CASE WHEN excluded.last_ts>last_ts THEN excluded.last_ts ELSE last_ts END",
        params![id, project, title, path, first_ts, last_ts, origin],
    )?;
    Ok(())
}

pub fn insert_result(conn: &Connection, r: &ResultInfo, project: &str) -> rusqlite::Result<()> {
    let ts = now_rfc3339();
    conn.execute(
        "INSERT INTO results(session_id,ts,day,project,duration_ms,duration_api_ms,num_turns,total_cost_usd) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![r.session_id, ts, local_day(&ts), project, r.duration_ms as i64, r.duration_api_ms as i64, r.num_turns as i64, r.total_cost_usd],
    )?;
    let id = conn.last_insert_rowid();
    for (model, m) in &r.model_usage {
        conn.execute(
            "INSERT INTO model_usage(result_id,session_id,model,input,output,cache_read,cache_write,cost_usd) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![id, r.session_id, model, m.input_tokens as i64, m.output_tokens as i64, m.cache_read_input_tokens as i64, m.cache_creation_input_tokens as i64, m.cost_usd],
        )?;
    }
    Ok(())
}

fn q<P: rusqlite::Params, F: FnMut(&rusqlite::Row) -> rusqlite::Result<Value>>(conn: &Connection, sql: &str, p: P, f: F) -> Vec<Value> {
    conn.prepare(sql)
        .and_then(|mut s| s.query_map(p, f).map(|r| r.filter_map(Result::ok).collect()))
        .unwrap_or_default()
}

fn tok_row(r: &rusqlite::Row, off: usize) -> rusqlite::Result<Value> {
    Ok(json!({
        "input": r.get::<_, i64>(off)?, "output": r.get::<_, i64>(off + 1)?,
        "cacheRead": r.get::<_, i64>(off + 2)?, "cacheWrite": r.get::<_, i64>(off + 3)?,
        "turns": r.get::<_, i64>(off + 4)?,
    }))
}

const SUMS: &str = "COALESCE(SUM(input),0),COALESCE(SUM(output),0),COALESCE(SUM(cache_read),0),COALESCE(SUM(cache_write),0),COUNT(*)";

/// All-time / today / per-day / per-project / per-model rollups.
pub fn usage_summary(conn: &Connection) -> Value {
    let today = local_day(&now_rfc3339());
    let one = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Value {
        conn.query_row(sql, p, |r| tok_row(r, 0)).unwrap_or(Value::Null)
    };
    let cost = |day: Option<&str>| -> f64 {
        match day {
            Some(d) => conn.query_row("SELECT COALESCE(SUM(total_cost_usd),0) FROM results WHERE day=?1", [d], |r| r.get(0)),
            None => conn.query_row("SELECT COALESCE(SUM(total_cost_usd),0) FROM results", [], |r| r.get(0)),
        }
        .unwrap_or(0.0)
    };
    json!({
        "today": one(&format!("SELECT {SUMS} FROM turns WHERE day=?1"), &[&today]),
        "allTime": one(&format!("SELECT {SUMS} FROM turns"), &[]),
        "todayCostUsd": cost(Some(&today)),
        "allTimeCostUsd": cost(None),
        "byDay": q(conn, &format!("SELECT day,{SUMS} FROM turns WHERE day<>'' GROUP BY day ORDER BY day DESC LIMIT 30"), [], |r| {
            let mut v = tok_row(r, 1)?; v["day"] = json!(r.get::<_, String>(0)?); Ok(v) }),
        "byProject": q(conn, &format!("SELECT project,{SUMS} FROM turns GROUP BY project ORDER BY SUM(input+output+cache_read+cache_write) DESC LIMIT 50"), [], |r| {
            let mut v = tok_row(r, 1)?; v["project"] = json!(r.get::<_, String>(0)?); Ok(v) }),
        "byModel": q(conn, &format!("SELECT model,{SUMS} FROM turns GROUP BY model ORDER BY SUM(input+output+cache_read+cache_write) DESC"), [], |r| {
            let mut v = tok_row(r, 1)?; v["model"] = json!(r.get::<_, String>(0)?); Ok(v) }),
    })
}

/// Exact counters, per-model table (tokens from turns, API-equivalent value from
/// recorded `result.modelUsage`) and per-message rows for one session.
pub fn session_stats(conn: &Connection, sid: &str) -> Value {
    let costs: HashMap<String, f64> = {
        let mut m = HashMap::new();
        for v in q(conn, "SELECT model,SUM(cost_usd) FROM model_usage WHERE session_id=?1 GROUP BY model", [sid], |r| {
            Ok(json!([r.get::<_, String>(0)?, r.get::<_, f64>(1)?])) }) {
            m.insert(v[0].as_str().unwrap_or("").to_string(), v[1].as_f64().unwrap_or(0.0));
        }
        m
    };
    let total = conn
        .query_row(&format!("SELECT {SUMS} FROM turns WHERE session_id=?1"), [sid], |r| tok_row(r, 0))
        .unwrap_or(Value::Null);
    let sub = conn
        .query_row(&format!("SELECT {SUMS} FROM turns WHERE session_id=?1 AND is_sub=1"), [sid], |r| tok_row(r, 0))
        .unwrap_or(Value::Null);
    let by_model = q(conn, &format!("SELECT model,{SUMS} FROM turns WHERE session_id=?1 GROUP BY model ORDER BY SUM(output) DESC"), [sid], |r| {
        let model: String = r.get(0)?;
        let mut v = tok_row(r, 1)?;
        v["costUsd"] = costs.get(&model).map(|c| json!(c)).unwrap_or(Value::Null);
        v["model"] = json!(model);
        Ok(v)
    });
    let total_cost: f64 = conn
        .query_row("SELECT COALESCE(SUM(total_cost_usd),0) FROM results WHERE session_id=?1", [sid], |r| r.get(0))
        .unwrap_or(0.0);
    let turns = q(conn, "SELECT msg_id,model,ts,input,output,cache_read,cache_write,is_sub FROM turns WHERE session_id=?1 ORDER BY ts, rowid", [sid], |r| {
        Ok(json!({
            "msgId": r.get::<_, String>(0)?, "model": r.get::<_, String>(1)?, "ts": r.get::<_, String>(2)?,
            "input": r.get::<_, i64>(3)?, "output": r.get::<_, i64>(4)?,
            "cacheRead": r.get::<_, i64>(5)?, "cacheWrite": r.get::<_, i64>(6)?, "sub": r.get::<_, i64>(7)? != 0,
        }))
    });
    json!({ "sessionId": sid, "total": total, "subagents": sub, "byModel": by_model, "totalCostUsd": total_cost, "turns": turns })
}

pub fn list_sessions(conn: &Connection, project: Option<&str>, query: &str) -> Vec<Value> {
    let like = format!("%{}%", query.replace('%', ""));
    q(conn,
        "SELECT s.session_id,s.project,s.title,s.last_ts,
                COALESCE((SELECT SUM(input+output+cache_read+cache_write) FROM turns t WHERE t.session_id=s.session_id),0)
         FROM sessions s
         WHERE s.path IS NOT NULL AND s.origin='app' AND (?1 IS NULL OR s.project=?1) AND (s.title LIKE ?2 OR s.session_id LIKE ?2 OR s.project LIKE ?2)
         ORDER BY s.last_ts DESC LIMIT 300",
        params![project, like],
        |r| Ok(json!({ "sessionId": r.get::<_, String>(0)?, "project": r.get::<_, String>(1)?, "title": r.get::<_, String>(2)?,
                       "lastTs": r.get::<_, String>(3)?, "tokens": r.get::<_, i64>(4)? })))
}

pub fn session_path(conn: &Connection, sid: &str) -> Option<String> {
    conn.query_row("SELECT path FROM sessions WHERE session_id=?1", [sid], |r| r.get::<_, Option<String>>(0)).ok().flatten()
}

pub fn session_project(conn: &Connection, sid: &str) -> String {
    conn.query_row("SELECT project FROM sessions WHERE session_id=?1", [sid], |r| r.get(0)).unwrap_or_default()
}
