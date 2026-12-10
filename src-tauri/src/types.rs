//! Serde structs matching the live `claude -p --output-format stream-json` schema
//! (verified against claude 2.1.341) plus the payloads we emit to the frontend.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

/// Raw `usage` object as emitted by the CLI (snake_case).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
}

/// Token counters as sent to the UI and stored in SQLite.
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl From<&Usage> for Tokens {
    fn from(u: &Usage) -> Self {
        Tokens {
            input: u.input_tokens,
            output: u.output_tokens,
            cache_read: u.cache_read_input_tokens,
            cache_write: u.cache_creation_input_tokens,
        }
    }
}

/// `system` / `init` event.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct InitInfo {
    pub session_id: String,
    pub model: String,
    pub tools: Vec<String>,
    pub claude_code_version: String,
    pub cwd: String,
    #[serde(rename = "permissionMode")]
    pub permission_mode: String,
}

/// One entry of `result.modelUsage`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModelUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    #[serde(rename = "costUSD")]
    pub cost_usd: f64,
}

/// `result` event.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ResultInfo {
    pub subtype: String,
    pub is_error: bool,
    pub result: String,
    pub session_id: String,
    pub duration_ms: u64,
    pub duration_api_ms: u64,
    pub num_turns: u64,
    pub total_cost_usd: f64,
    pub stop_reason: Option<String>,
    pub usage: Usage,
    #[serde(rename = "modelUsage")]
    pub model_usage: HashMap<String, ModelUsage>,
    pub permission_denials: Vec<Value>,
}

/// Payload for `claude-result`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultPayload {
    pub run_id: String,
    pub session_id: String,
    pub subtype: String,
    pub is_error: bool,
    pub result: String,
    pub duration_ms: u64,
    pub duration_api_ms: u64,
    pub num_turns: u64,
    pub total_cost_usd: f64,
    pub stop_reason: Option<String>,
    pub tokens: Tokens,
    pub model_usage: HashMap<String, ModelUsage>,
    pub permission_denials: Vec<Value>,
}

/// One assistant message's exact usage.
#[derive(Debug, Clone, Default)]
pub struct TurnRow {
    pub session_id: String,
    pub msg_id: String,
    pub project: String,
    pub model: String,
    pub ts: String,
    pub tokens: Tokens,
    pub is_sub: bool,
    pub source: &'static str,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthStatus {
    pub logged_in: bool,
    pub oauth: bool,
    pub auth_method: String,
    pub email: Option<String>,
    pub subscription: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RunRequest {
    pub prompt: String,
    pub cwd: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
}
