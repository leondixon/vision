use crate::routes::{AppState, AuthContext};
use crate::team::auth as team_auth;
use crate::ws::ServerEvent;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Extension, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use chrono::{DateTime, Duration as ChronoDuration, SecondsFormat, Utc};
use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fmt;
use std::net::SocketAddr;
use std::path::{Path as StdPath, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, Mutex as TokioMutex};
use uuid::Uuid;

const WEBHOOK_TIMEOUT_SECS: u64 = 15;
const REQUEST_EXPIRY_MINUTES: i64 = 30;
const TUNNEL_START_TIMEOUT_SECS: u64 = 20;
const DEFAULT_WAIT_TIMEOUT_SECS: u64 = 120;
const MIN_WAIT_TIMEOUT_SECS: u64 = 1;
const MAX_WAIT_TIMEOUT_SECS: u64 = 300;
const DEFAULT_REQUESTS_LIMIT: usize = 30;
const MAX_REQUESTS_LIMIT: usize = 100;
const MAX_CALLBACK_BODY_BYTES: usize = 1024 * 1024; // 1 MiB explicit body cap on callback route
const MAX_TRIGGER_PAYLOAD_BYTES: usize = 32 * 1024; // Matches team::routes::MAX_TRIGGER_PAYLOAD_BYTES

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn truncate_utf8_with_suffix(s: &str, max_bytes: usize, suffix: &str) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let budget = max_bytes.saturating_sub(suffix.len());
    let mut end = budget.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{suffix}", &s[..end])
}

/// Builds the persona trigger payload, truncating `data`, `answer`, `summary`, and `prompt`
/// as needed so the serialized JSON strictly stays within `max_bytes` (32 KiB).
fn build_bounded_trigger_payload(
    request_id: &str,
    bot_id: &str,
    bot_name: &str,
    prompt: &str,
    answer: &str,
    summary: Option<&str>,
    response_data: Option<&Value>,
    max_bytes: usize,
) -> Value {
    let full = json!({
        "request_id": request_id,
        "grok_bot_id": bot_id,
        "grok_bot_name": bot_name,
        "prompt": prompt,
        "answer": answer,
        "summary": summary,
        "data": response_data,
    });
    if serde_json::to_vec(&full)
        .map(|b| b.len() <= max_bytes)
        .unwrap_or(false)
    {
        return full;
    }

    let suffix = "… (truncated)";
    let mut prompt_s = truncate_utf8_with_suffix(prompt, 4 * 1024, suffix);
    let mut summary_opt = summary.map(|s| truncate_utf8_with_suffix(s, 2 * 1024, suffix));
    let mut data_val: Value = match response_data {
        Some(v) => {
            let v_len = serde_json::to_vec(v).map(|b| b.len()).unwrap_or(usize::MAX);
            if v_len <= 4 * 1024 {
                v.clone()
            } else {
                json!({ "_truncated": true, "original_bytes": v_len })
            }
        }
        None => Value::Null,
    };

    let mut answer_budget = max_bytes.saturating_sub(8 * 1024).max(1024);
    let mut answer_s = truncate_utf8_with_suffix(answer, answer_budget, suffix);

    for _ in 0..16 {
        let candidate = json!({
            "request_id": request_id,
            "grok_bot_id": bot_id,
            "grok_bot_name": bot_name,
            "prompt": prompt_s,
            "answer": answer_s,
            "summary": summary_opt,
            "data": data_val,
        });
        let len = serde_json::to_vec(&candidate)
            .map(|b| b.len())
            .unwrap_or(usize::MAX);
        if len <= max_bytes {
            return candidate;
        }
        if !data_val.is_null() {
            data_val = Value::Null;
            continue;
        }
        if answer_budget > 256 {
            answer_budget /= 2;
            answer_s = truncate_utf8_with_suffix(answer, answer_budget, suffix);
            continue;
        }
        prompt_s = truncate_utf8_with_suffix(&prompt_s, prompt_s.len() / 2, suffix);
        if let Some(ref s) = summary_opt {
            summary_opt = Some(truncate_utf8_with_suffix(s, s.len() / 2, suffix));
        }
        answer_s = truncate_utf8_with_suffix(&answer_s, answer_s.len() / 2, suffix);
    }

    json!({
        "request_id": request_id,
        "grok_bot_id": bot_id,
        "grok_bot_name": bot_name,
        "prompt": "",
        "answer": "(truncated)",
        "summary": Value::Null,
        "data": Value::Null,
    })
}

fn deserialize_double_option<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

// ============================================================================
// Public Wire Models
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrokBotConfigResponse {
    pub tunnel_mode: String,
    pub custom_callback_base_url: String,
    pub cloudflared_installed: bool,
    pub tunnel_running: bool,
    pub tunnel_url: Option<String>,
    pub tunnel_error: Option<String>,
    pub callback_port: u16,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PatchGrokBotConfigReq {
    #[serde(default)]
    pub tunnel_mode: Option<String>,
    #[serde(default)]
    pub custom_callback_base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrokBotView {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub role: String,
    pub webhook_url: String,
    pub has_bearer_token: bool,
    pub bearer_token_preview: String,
    pub default_target_persona_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateGrokBotReq {
    pub name: String,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    pub webhook_url: String,
    #[serde(default)]
    pub bearer_token: Option<String>,
    #[serde(default)]
    pub default_target_persona_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PatchGrokBotReq {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub slug: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub bearer_token: Option<String>,
    #[serde(default)]
    pub clear_bearer_token: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub default_target_persona_id: Option<Option<String>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AskGrokBotReq {
    pub prompt: String,
    #[serde(default)]
    pub payload: Option<Value>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub target_persona_id: Option<Option<String>>,
    #[serde(default)]
    pub wait: Option<bool>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrokBotRequestRecord {
    pub id: String,
    pub bot_id: String,
    pub bot_name: String,
    pub prompt: String,
    pub payload: Option<Value>,
    pub status: String,
    pub answer: Option<String>,
    pub summary: Option<String>,
    pub response_data: Option<Value>,
    pub error: Option<String>,
    pub target_persona_id: Option<String>,
    pub triggered_id: Option<String>,
    pub created_at: String,
    pub expires_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ListRequestsQuery {
    limit: Option<usize>,
}

// ============================================================================
// Internal Models & Helpers
// ============================================================================

#[derive(Clone)]
struct GrokBotRecord {
    id: String,
    name: String,
    slug: String,
    role: String,
    webhook_url: String,
    bearer_token: String,
    default_target_persona_id: Option<String>,
    created_at: String,
    updated_at: String,
}

impl fmt::Debug for GrokBotRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrokBotRecord")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("slug", &self.slug)
            .field("role", &self.role)
            .field("webhook_url", &self.webhook_url)
            .field("bearer_token", &"<redacted>")
            .field("default_target_persona_id", &self.default_target_persona_id)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

impl GrokBotRecord {
    fn to_view(&self) -> GrokBotView {
        GrokBotView {
            id: self.id.clone(),
            name: self.name.clone(),
            slug: self.slug.clone(),
            role: self.role.clone(),
            webhook_url: self.webhook_url.clone(),
            has_bearer_token: !self.bearer_token.is_empty(),
            bearer_token_preview: mask_bearer_token(&self.bearer_token),
            default_target_persona_id: self.default_target_persona_id.clone(),
            created_at: self.created_at.clone(),
            updated_at: self.updated_at.clone(),
        }
    }
}

struct StoredConfig {
    tunnel_mode: String,
    custom_callback_base_url: String,
}

struct RequestAuthRow {
    record: GrokBotRequestRecord,
    callback_token_hash: Option<String>,
}

fn mask_bearer_token(token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        "••••".to_string()
    } else {
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("••••{tail}")
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn generate_callback_token() -> Result<String, String> {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 32];
    rng.fill(&mut bytes)
        .map_err(|_| "Failed to generate cryptographic callback token".to_string())?;
    Ok(format!("gbc_{}", hex_encode(&bytes)))
}

fn sha256_hex(input: &[u8]) -> String {
    let d = digest::digest(&digest::SHA256, input);
    hex_encode(d.as_ref())
}

#[allow(deprecated)]
fn verify_callback_token(provided_token: &str, stored_hash_hex: &str) -> bool {
    let provided_hash = sha256_hex(provided_token.as_bytes());
    ring::constant_time::verify_slices_are_equal(
        provided_hash.as_bytes(),
        stored_hash_hex.as_bytes(),
    )
    .is_ok()
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "bot".to_string()
    } else if trimmed.len() > 56 {
        trimmed[..56].trim_end_matches('-').to_string()
    } else {
        trimmed
    }
}

fn validate_explicit_slug(raw: &str) -> Result<String, String> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.is_empty() || norm.len() > 64 {
        return Err("Slug must be between 1 and 64 characters".to_string());
    }
    let bytes = norm.as_bytes();
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return Err("Slug must start with a lowercase letter or digit".to_string());
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
    {
        return Err("Slug may only contain lowercase letters, digits, '-' and '_'".to_string());
    }
    Ok(norm)
}

fn validate_webhook_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("webhook_url is required".to_string());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("webhook_url must not contain whitespace".to_string());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "webhook_url must start with http:// or https://".to_string())?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() {
        return Err("webhook_url must include a host".to_string());
    }
    Ok(trimmed.to_string())
}

fn validate_custom_callback_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("custom_callback_base_url must not contain whitespace".to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("https://") {
        let host = rest.split('/').next().unwrap_or("");
        if host.is_empty() {
            return Err("custom_callback_base_url must include a host".to_string());
        }
        return Ok(trimmed.to_string());
    }
    for prefix in ["http://127.0.0.1", "http://localhost"] {
        if let Some(after) = trimmed.strip_prefix(prefix) {
            if after.is_empty() || after.starts_with(':') || after.starts_with('/') {
                return Ok(trimmed.to_string());
            }
        }
    }
    Err(
        "custom_callback_base_url must be empty or start with https:// (or http://127.0.0.1 / http://localhost)"
            .to_string(),
    )
}

fn extract_bearer_header(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(token.to_string())
}

fn is_executable_file(path: &StdPath) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub(crate) fn resolve_cloudflared_bin() -> Option<PathBuf> {
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join("cloudflared");
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    for fixed in [
        "/opt/homebrew/bin/cloudflared",
        "/usr/local/bin/cloudflared",
    ] {
        let p = PathBuf::from(fixed);
        if is_executable_file(&p) {
            return Some(p);
        }
    }
    None
}

/// Extracts a live `https://<host>.trycloudflare.com` quick-tunnel URL from a line of
/// `cloudflared` stdout/stderr output. Ignores `api.trycloudflare.com`.
pub(crate) fn extract_trycloudflare_url(line: &str) -> Option<String> {
    let mut search = line;
    while let Some(idx) = search.find("https://") {
        let after_scheme = &search[idx + "https://".len()..];
        let host_len = after_scheme
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'.')
            .count();
        let host = &after_scheme[..host_len];
        let host_lower = host.to_ascii_lowercase();
        if let Some(sub) = host_lower.strip_suffix(".trycloudflare.com") {
            if !sub.is_empty()
                && sub != "api"
                && !sub.starts_with('-')
                && !sub.ends_with('-')
                && !sub.contains("..")
            {
                return Some(format!("https://{host_lower}"));
            }
        }
        search = &after_scheme[host_len.max(1).min(after_scheme.len())..];
    }
    None
}

fn parse_callback_body(body: &[u8]) -> (String, Option<String>, Option<Value>) {
    if let Ok(val) = serde_json::from_slice::<Value>(body) {
        match val {
            Value::Object(map) => {
                let summary = map
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let response_data = map.get("data").cloned().filter(|v| !v.is_null());

                let value_to_text = |v: &Value| -> Option<String> {
                    match v {
                        Value::Null => None,
                        Value::String(s) => Some(s.clone()),
                        other => serde_json::to_string(other).ok(),
                    }
                };

                let answer = map
                    .get("answer")
                    .and_then(value_to_text)
                    .or_else(|| map.get("response").and_then(value_to_text))
                    .or_else(|| map.get("text").and_then(value_to_text))
                    .unwrap_or_else(|| {
                        serde_json::to_string(&Value::Object(map)).unwrap_or_default()
                    });
                (answer, summary, response_data)
            }
            Value::String(s) => (s, None, None),
            other => {
                let text = serde_json::to_string(&other).unwrap_or_default();
                (text, None, Some(other))
            }
        }
    } else {
        let text = String::from_utf8_lossy(body).trim().to_string();
        (text, None, None)
    }
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

// ============================================================================
// Tunnel Runtime & Manager
// ============================================================================

#[derive(Default)]
struct TunnelRuntime {
    callback_port: u16,
    callback_shutdown: Option<oneshot::Sender<()>>,
    child: Option<Child>,
    tunnel_url: Option<String>,
    tunnel_error: Option<String>,
}

struct GrokBotManagerInner {
    db: StdMutex<Connection>,
    http: reqwest::Client,
    waiters: Arc<StdMutex<HashMap<String, oneshot::Sender<GrokBotRequestRecord>>>>,
    tunnel: TokioMutex<TunnelRuntime>,
    active_pid: StdMutex<Option<u32>>,
}

impl Drop for GrokBotManagerInner {
    fn drop(&mut self) {
        self.kill_active_child_sync();
    }
}

impl GrokBotManagerInner {
    fn kill_active_child_sync(&self) {
        let pid = self
            .active_pid
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(pid) = pid {
            #[cfg(unix)]
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
            #[cfg(not(unix))]
            {
                let _ = pid;
            }
        }
        if let Ok(mut rt) = self.tunnel.try_lock() {
            if let Some(tx) = rt.callback_shutdown.take() {
                let _ = tx.send(());
            }
            if let Some(mut child) = rt.child.take() {
                let _ = child.start_kill();
            }
            rt.callback_port = 0;
            rt.tunnel_url = None;
        }
    }
}

/// Panic/cancel-safe guard that ensures a registered request waiter is always
/// removed from the in-memory map if not already resolved by a callback.
struct WaiterGuard {
    waiters: Arc<StdMutex<HashMap<String, oneshot::Sender<GrokBotRequestRecord>>>>,
    request_id: String,
}

impl Drop for WaiterGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = self.waiters.lock() {
            map.remove(&self.request_id);
        }
    }
}

#[derive(Clone)]
pub struct GrokBotManager {
    inner: Arc<GrokBotManagerInner>,
}

impl GrokBotManager {
    pub fn with_data_dir(data_dir: &StdPath) -> Result<Self, String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|e| format!("Failed to create data_dir for grok_bot.db: {e}"))?;
        let db_path = data_dir.join("grok_bot.db");
        let conn = Connection::open(&db_path)
            .map_err(|e| format!("Failed to open grok_bot.db at {}: {e}", db_path.display()))?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, String> {
        conn.execute_batch(
            "
            PRAGMA journal_mode=WAL;
            PRAGMA busy_timeout=5000;
            PRAGMA foreign_keys=ON;

            CREATE TABLE IF NOT EXISTS grok_bot_config (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                tunnel_mode TEXT NOT NULL DEFAULT 'cloudflared',
                custom_callback_base_url TEXT NOT NULL DEFAULT ''
            );

            INSERT OR IGNORE INTO grok_bot_config (id, tunnel_mode, custom_callback_base_url)
            VALUES (1, 'cloudflared', '');

            CREATE TABLE IF NOT EXISTS grok_bots (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                slug TEXT NOT NULL UNIQUE,
                role TEXT NOT NULL DEFAULT '',
                webhook_url TEXT NOT NULL,
                bearer_token TEXT NOT NULL DEFAULT '',
                default_target_persona_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS grok_bot_requests (
                id TEXT PRIMARY KEY,
                bot_id TEXT NOT NULL,
                bot_name TEXT NOT NULL,
                prompt TEXT NOT NULL,
                payload_json TEXT,
                status TEXT NOT NULL,
                answer TEXT,
                summary TEXT,
                response_data_json TEXT,
                error TEXT,
                target_persona_id TEXT,
                triggered_id TEXT,
                callback_token_hash TEXT,
                created_at TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                completed_at TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_grok_bot_requests_created
                ON grok_bot_requests(created_at DESC);
            ",
        )
        .map_err(|e| format!("Failed to initialize grok_bot.db tables: {e}"))?;

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(WEBHOOK_TIMEOUT_SECS))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Ok(Self {
            inner: Arc::new(GrokBotManagerInner {
                db: StdMutex::new(conn),
                http,
                waiters: Arc::new(StdMutex::new(HashMap::new())),
                tunnel: TokioMutex::new(TunnelRuntime::default()),
                active_pid: StdMutex::new(None),
            }),
        })
    }

    pub fn shutdown_sync(&self) {
        self.inner.kill_active_child_sync();
    }

    fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        let guard = self
            .inner
            .db
            .lock()
            .map_err(|_| "grok_bot.db lock poisoned".to_string())?;
        f(&guard)
    }

    // ------------------------------------------------------------------------
    // Config CRUD
    // ------------------------------------------------------------------------

    fn get_stored_config(&self) -> Result<StoredConfig, String> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT tunnel_mode, custom_callback_base_url FROM grok_bot_config WHERE id = 1",
                [],
                |r| {
                    Ok(StoredConfig {
                        tunnel_mode: r.get(0)?,
                        custom_callback_base_url: r.get(1)?,
                    })
                },
            )
            .map_err(|e| format!("Failed to read grok_bot_config: {e}"))
        })
    }

    fn update_stored_config(
        &self,
        tunnel_mode: Option<String>,
        custom_callback_base_url: Option<String>,
    ) -> Result<StoredConfig, String> {
        let mut current = self.get_stored_config()?;
        if let Some(mode_raw) = tunnel_mode {
            let norm = mode_raw.trim().to_ascii_lowercase();
            if !matches!(norm.as_str(), "cloudflared" | "custom") {
                return Err(format!(
                    "Invalid tunnel_mode '{norm}': expected 'cloudflared' or 'custom'"
                ));
            }
            current.tunnel_mode = norm;
        }
        if let Some(url_raw) = custom_callback_base_url {
            current.custom_callback_base_url = validate_custom_callback_base_url(&url_raw)?;
        }
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE grok_bot_config SET tunnel_mode = ?1, custom_callback_base_url = ?2 WHERE id = 1",
                params![current.tunnel_mode, current.custom_callback_base_url],
            )
            .map_err(|e| format!("Failed to update grok_bot_config: {e}"))?;
            Ok(())
        })?;
        Ok(current)
    }

    async fn build_config_response(&self) -> Result<GrokBotConfigResponse, String> {
        let stored = self.get_stored_config()?;
        let mut rt = self.inner.tunnel.lock().await;
        self.refresh_child_status_locked(&mut rt);
        let tunnel_running = rt.child.is_some() && rt.tunnel_url.is_some();
        Ok(GrokBotConfigResponse {
            tunnel_mode: stored.tunnel_mode,
            custom_callback_base_url: stored.custom_callback_base_url,
            cloudflared_installed: resolve_cloudflared_bin().is_some(),
            tunnel_running,
            tunnel_url: if tunnel_running {
                rt.tunnel_url.clone()
            } else {
                None
            },
            tunnel_error: rt.tunnel_error.clone(),
            callback_port: rt.callback_port,
        })
    }

    fn refresh_child_status_locked(&self, rt: &mut TunnelRuntime) {
        if let Some(child) = rt.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    rt.child = None;
                    rt.tunnel_url = None;
                    if rt.tunnel_error.is_none() {
                        rt.tunnel_error =
                            Some(format!("cloudflared exited unexpectedly ({status})"));
                    }
                    if let Ok(mut pid_guard) = self.inner.active_pid.lock() {
                        *pid_guard = None;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    rt.child = None;
                    rt.tunnel_url = None;
                    rt.tunnel_error = Some(format!("Failed to check cloudflared status: {e}"));
                    if let Ok(mut pid_guard) = self.inner.active_pid.lock() {
                        *pid_guard = None;
                    }
                }
            }
        }
    }

    async fn ensure_callback_listener_locked(
        rt: &mut TunnelRuntime,
        state: &AppState,
    ) -> Result<u16, String> {
        if rt.callback_port != 0 && rt.callback_shutdown.is_some() {
            return Ok(rt.callback_port);
        }
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|e| format!("Failed to bind dedicated callback listener: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to read callback listener address: {e}"))?
            .port();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let callback_app = callback_only_router(state.clone());
        tokio::spawn(async move {
            let _ = axum::serve(listener, callback_app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });
        rt.callback_port = port;
        rt.callback_shutdown = Some(shutdown_tx);
        Ok(port)
    }

    #[cfg(test)]
    pub(crate) async fn start_callback_listener_only(
        &self,
        state: AppState,
    ) -> Result<u16, String> {
        let mut rt = self.inner.tunnel.lock().await;
        Self::ensure_callback_listener_locked(&mut rt, &state).await
    }

    pub async fn start_tunnel(
        &self,
        state: &AppState,
    ) -> Result<GrokBotConfigResponse, (StatusCode, String)> {
        let mut rt = self.inner.tunnel.lock().await;
        self.refresh_child_status_locked(&mut rt);

        if rt.child.is_some() && rt.tunnel_url.is_some() {
            drop(rt);
            return self
                .build_config_response()
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e));
        }

        // Clean up any leftover child handle before starting fresh
        if let Some(mut old_child) = rt.child.take() {
            let _ = old_child.kill().await;
        }
        if let Ok(mut pid_guard) = self.inner.active_pid.lock() {
            *pid_guard = None;
        }
        rt.tunnel_url = None;
        rt.tunnel_error = None;

        let Some(bin) = resolve_cloudflared_bin() else {
            let msg = "cloudflared is not installed. Install it (e.g. `brew install cloudflared`) or switch to Custom HTTPS URL mode.".to_string();
            rt.tunnel_error = Some(msg.clone());
            return Err((StatusCode::BAD_REQUEST, msg));
        };

        let callback_port = match Self::ensure_callback_listener_locked(&mut rt, state).await {
            Ok(p) => p,
            Err(e) => {
                rt.tunnel_error = Some(e.clone());
                return Err((StatusCode::INTERNAL_SERVER_ERROR, e));
            }
        };

        let target_url = format!("http://127.0.0.1:{callback_port}");
        let mut child = match Command::new(&bin)
            .args(["tunnel", "--no-autoupdate", "--url", &target_url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                if let Some(tx) = rt.callback_shutdown.take() {
                    let _ = tx.send(());
                }
                rt.callback_port = 0;
                let msg = format!("Failed to spawn cloudflared ({}): {e}", bin.display());
                rt.tunnel_error = Some(msg.clone());
                return Err((StatusCode::BAD_GATEWAY, msg));
            }
        };

        if let Ok(mut pid_guard) = self.inner.active_pid.lock() {
            *pid_guard = child.id();
        }

        let (line_tx, mut line_rx) = mpsc::channel::<String>(64);

        if let Some(stdout) = child.stdout.take() {
            let tx = line_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                let mut forward_open = true;
                while let Ok(Some(line)) = reader.next_line().await {
                    if forward_open && tx.send(line).await.is_err() {
                        forward_open = false;
                    }
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let tx = line_tx.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                let mut forward_open = true;
                while let Ok(Some(line)) = reader.next_line().await {
                    if forward_open && tx.send(line).await.is_err() {
                        forward_open = false;
                    }
                }
            });
        }
        drop(line_tx);

        let deadline = tokio::time::Instant::now() + Duration::from_secs(TUNNEL_START_TIMEOUT_SECS);
        let mut recent_lines: Vec<String> = Vec::new();
        let mut discovered_url: Option<String> = None;

        loop {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                break;
            }
            let remaining = deadline - now;
            match tokio::time::timeout(remaining, line_rx.recv()).await {
                Ok(Some(line)) => {
                    if let Some(url) = extract_trycloudflare_url(&line) {
                        discovered_url = Some(url);
                        break;
                    }
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        if recent_lines.len() >= 8 {
                            recent_lines.remove(0);
                        }
                        recent_lines.push(trimmed.to_string());
                    }
                }
                Ok(None) => break, // Process closed stdout/stderr before emitting URL
                Err(_) => break,   // Timeout elapsed
            }
        }

        if let Some(url) = discovered_url {
            rt.child = Some(child);
            rt.tunnel_url = Some(url);
            rt.tunnel_error = None;
            drop(rt);
            return self
                .build_config_response()
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e));
        }

        // Failed to discover URL — clean up child and callback listener cleanly
        let _ = child.kill().await;
        let _ = child.wait().await;
        if let Ok(mut pid_guard) = self.inner.active_pid.lock() {
            *pid_guard = None;
        }
        if let Some(tx) = rt.callback_shutdown.take() {
            let _ = tx.send(());
        }
        rt.callback_port = 0;
        let detail = if recent_lines.is_empty() {
            format!("Timed out after {TUNNEL_START_TIMEOUT_SECS}s waiting for cloudflared tunnel URL")
        } else {
            format!(
                "cloudflared did not produce a trycloudflare.com URL: {}",
                recent_lines.join(" | ")
            )
        };
        rt.tunnel_error = Some(detail.clone());
        Err((StatusCode::BAD_GATEWAY, detail))
    }

    pub async fn stop_tunnel(&self) -> Result<GrokBotConfigResponse, String> {
        {
            let mut rt = self.inner.tunnel.lock().await;
            if let Some(mut child) = rt.child.take() {
                let _ = child.kill().await;
                let _ = child.wait().await;
            }
            if let Ok(mut pid_guard) = self.inner.active_pid.lock() {
                *pid_guard = None;
            }
            if let Some(tx) = rt.callback_shutdown.take() {
                let _ = tx.send(());
            }
            rt.callback_port = 0;
            rt.tunnel_url = None;
            rt.tunnel_error = None;
        }
        self.build_config_response().await
    }

    // ------------------------------------------------------------------------
    // Bot CRUD
    // ------------------------------------------------------------------------

    fn row_to_bot(r: &rusqlite::Row<'_>) -> rusqlite::Result<GrokBotRecord> {
        Ok(GrokBotRecord {
            id: r.get(0)?,
            name: r.get(1)?,
            slug: r.get(2)?,
            role: r.get(3)?,
            webhook_url: r.get(4)?,
            bearer_token: r.get(5)?,
            default_target_persona_id: r.get(6)?,
            created_at: r.get(7)?,
            updated_at: r.get(8)?,
        })
    }

    fn list_bots(&self) -> Result<Vec<GrokBotView>, String> {
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, name, slug, role, webhook_url, bearer_token, default_target_persona_id, created_at, updated_at
                     FROM grok_bots
                     ORDER BY created_at ASC",
                )
                .map_err(|e| e.to_string())?;
            let bots = stmt
                .query_map([], Self::row_to_bot)
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(bots.into_iter().map(|b| b.to_view()).collect())
        })
    }

    fn get_bot_by_id(&self, id: &str) -> Result<Option<GrokBotRecord>, String> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, name, slug, role, webhook_url, bearer_token, default_target_persona_id, created_at, updated_at
                 FROM grok_bots WHERE id = ?1",
                params![id],
                Self::row_to_bot,
            )
            .optional()
            .map_err(|e| e.to_string())
        })
    }

    fn resolve_bot(&self, id_or_slug: &str) -> Result<Option<GrokBotRecord>, String> {
        let needle = id_or_slug.trim();
        if needle.is_empty() {
            return Ok(None);
        }
        self.with_conn(|conn| {
            // 1. Exact ID
            if let Some(b) = conn
                .query_row(
                    "SELECT id, name, slug, role, webhook_url, bearer_token, default_target_persona_id, created_at, updated_at
                     FROM grok_bots WHERE id = ?1",
                    params![needle],
                    Self::row_to_bot,
                )
                .optional()
                .map_err(|e| e.to_string())?
            {
                return Ok(Some(b));
            }
            // 2. Case-insensitive slug
            let lower = needle.to_ascii_lowercase();
            if let Some(b) = conn
                .query_row(
                    "SELECT id, name, slug, role, webhook_url, bearer_token, default_target_persona_id, created_at, updated_at
                     FROM grok_bots WHERE LOWER(slug) = ?1",
                    params![lower],
                    Self::row_to_bot,
                )
                .optional()
                .map_err(|e| e.to_string())?
            {
                return Ok(Some(b));
            }
            // 3. Case-insensitive name
            conn.query_row(
                "SELECT id, name, slug, role, webhook_url, bearer_token, default_target_persona_id, created_at, updated_at
                 FROM grok_bots WHERE LOWER(name) = ?1",
                params![lower],
                Self::row_to_bot,
            )
            .optional()
            .map_err(|e| e.to_string())
        })
    }

    fn slug_exists(conn: &Connection, slug: &str, exclude_id: Option<&str>) -> Result<bool, String> {
        let count: i64 = match exclude_id {
            Some(eid) => conn
                .query_row(
                    "SELECT COUNT(*) FROM grok_bots WHERE LOWER(slug) = LOWER(?1) AND id != ?2",
                    params![slug, eid],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?,
            None => conn
                .query_row(
                    "SELECT COUNT(*) FROM grok_bots WHERE LOWER(slug) = LOWER(?1)",
                    params![slug],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?,
        };
        Ok(count > 0)
    }

    fn create_bot(&self, req: CreateGrokBotReq) -> Result<GrokBotView, (StatusCode, String)> {
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err((StatusCode::BAD_REQUEST, "name is required".to_string()));
        }
        let webhook_url =
            validate_webhook_url(&req.webhook_url).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        let role = req.role.unwrap_or_default().trim().to_string();
        let bearer_token = req.bearer_token.unwrap_or_default().trim().to_string();
        let default_target_persona_id = req
            .default_target_persona_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let explicit_slug = req
            .slug
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(validate_explicit_slug)
            .transpose()
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

        let now = Utc::now().to_rfc3339();
        let short = &Uuid::new_v4().simple().to_string()[..8];
        let id = format!("gb_{short}");

        let record = self
            .with_conn(|conn| {
                let slug = if let Some(s) = explicit_slug {
                    if Self::slug_exists(conn, &s, None)? {
                        return Err(format!("CONFLICT:A Grok Bot with slug '{s}' already exists"));
                    }
                    s
                } else {
                    let base = slugify(&name);
                    let mut candidate = base.clone();
                    let mut suffix = 2u32;
                    while Self::slug_exists(conn, &candidate, None)? {
                        candidate = format!("{base}-{suffix}");
                        suffix += 1;
                    }
                    candidate
                };

                conn.execute(
                    "INSERT INTO grok_bots (id, name, slug, role, webhook_url, bearer_token, default_target_persona_id, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        id,
                        name,
                        slug,
                        role,
                        webhook_url,
                        bearer_token,
                        default_target_persona_id,
                        now,
                        now
                    ],
                )
                .map_err(|e| e.to_string())?;

                Ok(GrokBotRecord {
                    id,
                    name,
                    slug,
                    role,
                    webhook_url,
                    bearer_token,
                    default_target_persona_id,
                    created_at: now.clone(),
                    updated_at: now,
                })
            })
            .map_err(|e| {
                if let Some(msg) = e.strip_prefix("CONFLICT:") {
                    (StatusCode::CONFLICT, msg.to_string())
                } else {
                    (StatusCode::INTERNAL_SERVER_ERROR, e)
                }
            })?;

        Ok(record.to_view())
    }

    fn update_bot(
        &self,
        id: &str,
        req: PatchGrokBotReq,
    ) -> Result<GrokBotView, (StatusCode, String)> {
        let mut existing = self
            .get_bot_by_id(id)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, format!("Grok Bot '{id}' not found")))?;

        if let Some(name_raw) = req.name {
            let trimmed = name_raw.trim();
            if trimmed.is_empty() {
                return Err((StatusCode::BAD_REQUEST, "name cannot be empty".to_string()));
            }
            existing.name = trimmed.to_string();
        }
        if let Some(slug_raw) = req.slug {
            let trimmed = slug_raw.trim();
            if !trimmed.is_empty() {
                existing.slug = validate_explicit_slug(trimmed)
                    .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
            }
        }
        if let Some(role_raw) = req.role {
            existing.role = role_raw.trim().to_string();
        }
        if let Some(url_raw) = req.webhook_url {
            existing.webhook_url =
                validate_webhook_url(&url_raw).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        }
        if req.clear_bearer_token == Some(true) {
            existing.bearer_token.clear();
        } else if let Some(tok_raw) = req.bearer_token {
            let trimmed = tok_raw.trim();
            if !trimmed.is_empty() {
                existing.bearer_token = trimmed.to_string();
            }
        }
        if let Some(opt_pid) = req.default_target_persona_id {
            existing.default_target_persona_id = opt_pid
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        existing.updated_at = Utc::now().to_rfc3339();

        self.with_conn(|conn| {
            if Self::slug_exists(conn, &existing.slug, Some(&existing.id))? {
                return Err(format!(
                    "CONFLICT:A Grok Bot with slug '{}' already exists",
                    existing.slug
                ));
            }
            conn.execute(
                "UPDATE grok_bots
                 SET name = ?2, slug = ?3, role = ?4, webhook_url = ?5, bearer_token = ?6,
                     default_target_persona_id = ?7, updated_at = ?8
                 WHERE id = ?1",
                params![
                    existing.id,
                    existing.name,
                    existing.slug,
                    existing.role,
                    existing.webhook_url,
                    existing.bearer_token,
                    existing.default_target_persona_id,
                    existing.updated_at
                ],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .map_err(|e| {
            if let Some(msg) = e.strip_prefix("CONFLICT:") {
                (StatusCode::CONFLICT, msg.to_string())
            } else {
                (StatusCode::INTERNAL_SERVER_ERROR, e)
            }
        })?;

        Ok(existing.to_view())
    }

    fn delete_bot(&self, id: &str) -> Result<bool, String> {
        self.with_conn(|conn| {
            let affected = conn
                .execute("DELETE FROM grok_bots WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            Ok(affected > 0)
        })
    }

    // ------------------------------------------------------------------------
    // Requests Persistence
    // ------------------------------------------------------------------------

    fn row_to_request_auth(r: &rusqlite::Row<'_>) -> rusqlite::Result<RequestAuthRow> {
        let payload_json: Option<String> = r.get(4)?;
        let response_data_json: Option<String> = r.get(8)?;
        let payload = payload_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let response_data = response_data_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok());
        let callback_token_hash: Option<String> = r.get(12)?;
        Ok(RequestAuthRow {
            record: GrokBotRequestRecord {
                id: r.get(0)?,
                bot_id: r.get(1)?,
                bot_name: r.get(2)?,
                prompt: r.get(3)?,
                payload,
                status: r.get(5)?,
                answer: r.get(6)?,
                summary: r.get(7)?,
                response_data,
                error: r.get(9)?,
                target_persona_id: r.get(10)?,
                triggered_id: r.get(11)?,
                created_at: r.get(13)?,
                expires_at: r.get(14)?,
                completed_at: r.get(15)?,
            },
            callback_token_hash,
        })
    }

    fn insert_request(
        &self,
        record: &GrokBotRequestRecord,
        callback_token_hash: &str,
    ) -> Result<(), String> {
        let payload_json = record
            .payload
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| format!("Failed to serialize payload: {e}"))?;
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO grok_bot_requests (
                    id, bot_id, bot_name, prompt, payload_json, status, answer, summary,
                    response_data_json, error, target_persona_id, triggered_id,
                    callback_token_hash, created_at, expires_at, completed_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    record.id,
                    record.bot_id,
                    record.bot_name,
                    record.prompt,
                    payload_json,
                    record.status,
                    record.answer,
                    record.summary,
                    Option::<String>::None,
                    record.error,
                    record.target_persona_id,
                    record.triggered_id,
                    callback_token_hash,
                    record.created_at,
                    record.expires_at,
                    record.completed_at,
                ],
            )
            .map_err(|e| format!("Failed to insert grok_bot_request: {e}"))?;
            Ok(())
        })
    }

    fn get_request_auth_row(&self, id: &str) -> Result<Option<RequestAuthRow>, String> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, bot_id, bot_name, prompt, payload_json, status, answer, summary,
                        response_data_json, error, target_persona_id, triggered_id,
                        callback_token_hash, created_at, expires_at, completed_at
                 FROM grok_bot_requests WHERE id = ?1",
                params![id],
                Self::row_to_request_auth,
            )
            .optional()
            .map_err(|e| e.to_string())
        })
    }

    fn expire_stale_pending_requests(&self) -> Result<(), String> {
        let now = now_rfc3339();
        let expired_ids: Vec<String> = self.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id FROM grok_bot_requests
                     WHERE status = 'pending' AND expires_at < ?1",
                )
                .map_err(|e| e.to_string())?;
            let ids = stmt
                .query_map(params![now], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            if !ids.is_empty() {
                conn.execute(
                    "UPDATE grok_bot_requests
                     SET status = 'expired', callback_token_hash = NULL
                     WHERE status = 'pending' AND expires_at < ?1",
                    params![now],
                )
                .map_err(|e| e.to_string())?;
            }
            Ok(ids)
        })?;
        if !expired_ids.is_empty() {
            if let Ok(mut map) = self.inner.waiters.lock() {
                for id in expired_ids {
                    map.remove(&id);
                }
            }
        }
        Ok(())
    }

    fn get_request(&self, id: &str) -> Result<Option<GrokBotRequestRecord>, String> {
        let _ = self.expire_stale_pending_requests();
        Ok(self.get_request_auth_row(id)?.map(|row| row.record))
    }

    fn list_requests(&self, limit: usize) -> Result<Vec<GrokBotRequestRecord>, String> {
        let _ = self.expire_stale_pending_requests();
        let clamped = limit.clamp(1, MAX_REQUESTS_LIMIT) as i64;
        self.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, bot_id, bot_name, prompt, payload_json, status, answer, summary,
                            response_data_json, error, target_persona_id, triggered_id,
                            callback_token_hash, created_at, expires_at, completed_at
                     FROM grok_bot_requests
                     ORDER BY created_at DESC, rowid DESC
                     LIMIT ?1",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![clamped], Self::row_to_request_auth)
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            Ok(rows.into_iter().map(|r| r.record).collect())
        })
    }

    fn mark_request_failed(
        &self,
        id: &str,
        error_msg: &str,
    ) -> Result<Option<GrokBotRequestRecord>, String> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE grok_bot_requests
                 SET status = 'failed', error = ?2, callback_token_hash = NULL, completed_at = ?3
                 WHERE id = ?1 AND status = 'pending'",
                params![id, error_msg, now],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })?;
        self.get_request(id)
    }

    fn mark_request_expired(&self, id: &str) -> Result<Option<GrokBotRequestRecord>, String> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE grok_bot_requests
                 SET status = 'expired', callback_token_hash = NULL
                 WHERE id = ?1 AND status = 'pending'",
                params![id],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })?;
        self.get_request(id)
    }

    /// Atomically consumes a pending callback token and stores the response.
    /// Returns `Ok(true)` if this caller won the atomic transition, `Ok(false)` on replay/race.
    fn consume_callback_atomically(
        &self,
        id: &str,
        answer: &str,
        summary: Option<&str>,
        response_data: Option<&Value>,
    ) -> Result<bool, String> {
        let response_data_json = response_data
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| format!("Failed to serialize response_data: {e}"))?;
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let affected = conn
                .execute(
                    "UPDATE grok_bot_requests
                     SET status = 'completed',
                         answer = ?2,
                         summary = ?3,
                         response_data_json = ?4,
                         callback_token_hash = NULL,
                         completed_at = ?5
                     WHERE id = ?1 AND status = 'pending' AND callback_token_hash IS NOT NULL",
                    params![id, answer, summary, response_data_json, now],
                )
                .map_err(|e| e.to_string())?;
            Ok(affected == 1)
        })
    }

    fn set_request_triggered_id(&self, id: &str, triggered_id: &str) -> Result<(), String> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE grok_bot_requests SET triggered_id = ?2 WHERE id = ?1",
                params![id, triggered_id],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    fn set_request_error(&self, id: &str, error: &str) -> Result<(), String> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE grok_bot_requests SET error = ?2 WHERE id = ?1",
                params![id, error],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    #[cfg(test)]
    fn force_request_expires_at(&self, id: &str, expires_at: &str) -> Result<(), String> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE grok_bot_requests SET expires_at = ?2 WHERE id = ?1",
                params![id, expires_at],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
    }

    fn notify_waiter(&self, record: &GrokBotRequestRecord) {
        if let Ok(mut map) = self.inner.waiters.lock() {
            if let Some(tx) = map.remove(&record.id) {
                let _ = tx.send(record.clone());
            }
        }
    }

    async fn resolve_callback_base_url(
        &self,
        state: &AppState,
    ) -> Result<String, (StatusCode, String)> {
        // 1. Environment override (great for tests and scripted deployments)
        if let Ok(override_url) = env::var("CLANKERS_GROK_BOT_CALLBACK_BASE_URL") {
            let trimmed = override_url.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }

        let cfg = self
            .get_stored_config()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

        // 2. Custom static HTTPS callback URL mode
        if cfg.tunnel_mode == "custom" {
            let url = cfg.custom_callback_base_url.trim().trim_end_matches('/');
            if url.is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Custom callback base URL is not configured. Set custom_callback_base_url in Grok Bot settings or switch to cloudflared mode.".to_string(),
                ));
            }
            return Ok(url.to_string());
        }

        // 3. Managed cloudflared quick tunnel mode (auto-start if not already running)
        let existing_url = {
            let mut rt = self.inner.tunnel.lock().await;
            self.refresh_child_status_locked(&mut rt);
            if rt.child.is_some() {
                rt.tunnel_url.clone()
            } else {
                None
            }
        };
        if let Some(url) = existing_url {
            return Ok(url.trim_end_matches('/').to_string());
        }

        let started = self.start_tunnel(state).await?;
        started
            .tunnel_url
            .map(|u| u.trim_end_matches('/').to_string())
            .ok_or_else(|| {
                (
                    StatusCode::BAD_GATEWAY,
                    "cloudflared tunnel started without a public URL".to_string(),
                )
            })
    }
}

// ============================================================================
// Routers & HTTP Handlers
// ============================================================================

pub fn grok_bot_router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/integrations/grok-bot/config",
            get(get_config).patch(patch_config),
        )
        .route(
            "/api/integrations/grok-bot/tunnel/start",
            post(start_tunnel_handler),
        )
        .route(
            "/api/integrations/grok-bot/tunnel/stop",
            post(stop_tunnel_handler),
        )
        .route(
            "/api/integrations/grok-bot/bots",
            get(list_bots).post(create_bot),
        )
        .route(
            "/api/integrations/grok-bot/bots/{id}",
            patch(update_bot).delete(delete_bot),
        )
        .route(
            "/api/integrations/grok-bot/bots/{id_or_slug}/ask",
            post(ask_bot),
        )
        .route("/api/integrations/grok-bot/requests", get(list_requests))
        .route("/api/integrations/grok-bot/requests/{id}", get(get_request))
        .route(
            "/api/integrations/grok-bot/callback/{request_id}",
            post(handle_grok_bot_callback).layer(DefaultBodyLimit::max(MAX_CALLBACK_BODY_BYTES)),
        )
}

/// Dedicated callback-only Axum router exposed over the local ephemeral listener
/// targeted by `cloudflared`. Deliberately mounts NO other routes.
pub fn callback_only_router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/integrations/grok-bot/callback/{request_id}",
            post(handle_grok_bot_callback).layer(DefaultBodyLimit::max(MAX_CALLBACK_BODY_BYTES)),
        )
        .with_state(state)
}

async fn get_config(State(state): State<AppState>) -> Response {
    match state.grok_bot.build_config_response().await {
        Ok(cfg) => Json(cfg).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn patch_config(
    State(state): State<AppState>,
    Json(req): Json<PatchGrokBotConfigReq>,
) -> Response {
    if let Err(e) = state
        .grok_bot
        .update_stored_config(req.tunnel_mode, req.custom_callback_base_url)
    {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    match state.grok_bot.build_config_response().await {
        Ok(cfg) => Json(cfg).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn start_tunnel_handler(State(state): State<AppState>) -> Response {
    match state.grok_bot.start_tunnel(&state).await {
        Ok(cfg) => Json(cfg).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn stop_tunnel_handler(State(state): State<AppState>) -> Response {
    match state.grok_bot.stop_tunnel().await {
        Ok(cfg) => Json(cfg).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_bots(State(state): State<AppState>) -> Response {
    match state.grok_bot.list_bots() {
        Ok(bots) => Json(bots).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_bot(
    State(state): State<AppState>,
    Json(req): Json<CreateGrokBotReq>,
) -> Response {
    match state.grok_bot.create_bot(req) {
        Ok(view) => (StatusCode::CREATED, Json(view)).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchGrokBotReq>,
) -> Response {
    match state.grok_bot.update_bot(&id, req) {
        Ok(view) => Json(view).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn delete_bot(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.grok_bot.delete_bot(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, format!("Grok Bot '{id}' not found")),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_requests(
    State(state): State<AppState>,
    Query(q): Query<ListRequestsQuery>,
) -> Response {
    let limit = q
        .limit
        .unwrap_or(DEFAULT_REQUESTS_LIMIT)
        .clamp(1, MAX_REQUESTS_LIMIT);
    match state.grok_bot.list_requests(limit) {
        Ok(reqs) => Json(reqs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_request(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.grok_bot.get_request(&id) {
        Ok(Some(rec)) => Json(rec).into_response(),
        Ok(None) => err_resp(
            StatusCode::NOT_FOUND,
            format!("Grok Bot request '{id}' not found"),
        ),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn ask_bot(
    State(state): State<AppState>,
    Path(id_or_slug): Path<String>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(req): Json<AskGrokBotReq>,
) -> Response {
    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "prompt is required".to_string());
    }

    let bot = match state.grok_bot.resolve_bot(&id_or_slug) {
        Ok(Some(b)) => b,
        Ok(None) => {
            return err_resp(
                StatusCode::NOT_FOUND,
                format!("Grok Bot '{id_or_slug}' not found"),
            )
        }
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let target_persona_id = match req.target_persona_id {
        Some(opt) => opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        None => bot.default_target_persona_id.clone(),
    };

    if let Some(ref target_pid) = target_persona_id {
        if team_auth::principal(auth_ext).is_self_trigger(target_pid) {
            return err_resp(
                StatusCode::CONFLICT,
                format!("Persona '{target_pid}' cannot trigger itself via Grok Bot"),
            );
        }
    }

    let callback_base = match state.grok_bot.resolve_callback_base_url(&state).await {
        Ok(base) => base,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let callback_token = match generate_callback_token() {
        Ok(t) => t,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let token_hash = sha256_hex(callback_token.as_bytes());

    let now = Utc::now();
    let expires_at = now + ChronoDuration::minutes(REQUEST_EXPIRY_MINUTES);
    let request_id = format!("gbr_{}", Uuid::new_v4());

    let record = GrokBotRequestRecord {
        id: request_id.clone(),
        bot_id: bot.id.clone(),
        bot_name: bot.name.clone(),
        prompt: prompt.clone(),
        payload: req.payload.clone(),
        status: "pending".to_string(),
        answer: None,
        summary: None,
        response_data: None,
        error: None,
        target_persona_id,
        triggered_id: None,
        created_at: now.to_rfc3339_opts(SecondsFormat::Micros, true),
        expires_at: expires_at.to_rfc3339_opts(SecondsFormat::Micros, true),
        completed_at: None,
    };

    if let Err(e) = state.grok_bot.insert_request(&record, &token_hash) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let should_wait = req.wait == Some(true);
    // Register in-memory waiter BEFORE firing the outbound webhook so an immediate
    // callback can never race ahead of our receiver.
    let (waiter_rx, _waiter_guard) = if should_wait {
        let (tx, rx) = oneshot::channel::<GrokBotRequestRecord>();
        if let Ok(mut map) = state.grok_bot.inner.waiters.lock() {
            map.insert(request_id.clone(), tx);
        }
        (
            Some(rx),
            Some(WaiterGuard {
                waiters: state.grok_bot.inner.waiters.clone(),
                request_id: request_id.clone(),
            }),
        )
    } else {
        (None, None)
    };

    let callback_url = format!("{callback_base}/api/integrations/grok-bot/callback/{request_id}");
    let outbound_body = json!({
        "request_id": request_id,
        "prompt": prompt,
        "payload": req.payload,
        "callback_url": callback_url,
        "callback_token": callback_token,
    });

    let mut http_req = state.grok_bot.inner.http.post(&bot.webhook_url);
    if !bot.bearer_token.is_empty() {
        http_req = http_req.bearer_auth(&bot.bearer_token);
    }

    let send_res = http_req.json(&outbound_body).send().await;
    let webhook_err = match send_res {
        Ok(resp) if resp.status().is_success() => None,
        Ok(resp) => {
            let status = resp.status();
            let body_snippet = resp
                .text()
                .await
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect::<String>();
            if body_snippet.trim().is_empty() {
                Some(format!("Webhook returned HTTP {status}"))
            } else {
                Some(format!("Webhook returned HTTP {status}: {}", body_snippet.trim()))
            }
        }
        Err(e) => Some(format!("Webhook request failed: {e}")),
    };

    if let Some(err_msg) = webhook_err {
        drop(_waiter_guard);
        let failed_record = state
            .grok_bot
            .mark_request_failed(&request_id, &err_msg)
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                let mut r = record.clone();
                r.status = "failed".to_string();
                r.error = Some(err_msg.clone());
                r.completed_at = Some(Utc::now().to_rfc3339());
                r
            });
        state
            .events
            .publish(ServerEvent::GrokBotRequest(failed_record.clone()));
        return (
            StatusCode::BAD_GATEWAY,
            Json(json!({
                "error": err_msg,
                "request": failed_record,
            })),
        )
            .into_response();
    }

    // Publish pending event only if the callback has not already completed synchronously
    let current = state
        .grok_bot
        .get_request(&request_id)
        .ok()
        .flatten()
        .unwrap_or_else(|| record.clone());
    if current.status == "pending" {
        state
            .events
            .publish(ServerEvent::GrokBotRequest(current.clone()));
    }

    if let Some(rx) = waiter_rx {
        let timeout_secs = req
            .timeout_secs
            .unwrap_or(DEFAULT_WAIT_TIMEOUT_SECS)
            .clamp(MIN_WAIT_TIMEOUT_SECS, MAX_WAIT_TIMEOUT_SECS);
        match tokio::time::timeout(Duration::from_secs(timeout_secs), rx).await {
            Ok(Ok(completed)) => return Json(completed).into_response(),
            Ok(Err(_)) | Err(_) => {
                // Clean up waiter via guard drop and return latest DB state (still 200 OK)
                let latest = state
                    .grok_bot
                    .get_request(&request_id)
                    .ok()
                    .flatten()
                    .unwrap_or(current);
                return Json(latest).into_response();
            }
        }
    }

    Json(current).into_response()
}

async fn handle_grok_bot_callback(
    State(state): State<AppState>,
    Path(request_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(provided_token) = extract_bearer_header(&headers) else {
        return err_resp(
            StatusCode::UNAUTHORIZED,
            "Missing or invalid Authorization Bearer token".to_string(),
        );
    };

    let row = match state.grok_bot.get_request_auth_row(&request_id) {
        Ok(Some(r)) => r,
        Ok(None) => {
            return err_resp(
                StatusCode::NOT_FOUND,
                format!("Grok Bot request '{request_id}' not found"),
            )
        }
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if row.record.status == "expired" {
        return err_resp(StatusCode::GONE, "Callback token has expired".to_string());
    }

    if row.record.status != "pending" {
        return err_resp(
            StatusCode::CONFLICT,
            format!(
                "Callback already processed (status: {})",
                row.record.status
            ),
        );
    }

    let Some(stored_hash) = row.callback_token_hash.as_deref() else {
        return err_resp(
            StatusCode::CONFLICT,
            "Callback token has already been consumed".to_string(),
        );
    };

    if let Ok(expires_dt) = DateTime::parse_from_rfc3339(&row.record.expires_at) {
        if Utc::now() > expires_dt.with_timezone(&Utc) {
            if let Ok(Some(expired_rec)) = state.grok_bot.mark_request_expired(&request_id) {
                state
                    .events
                    .publish(ServerEvent::GrokBotRequest(expired_rec.clone()));
                state.grok_bot.notify_waiter(&expired_rec);
            }
            return err_resp(StatusCode::GONE, "Callback token has expired".to_string());
        }
    }

    if !verify_callback_token(&provided_token, stored_hash) {
        return err_resp(
            StatusCode::UNAUTHORIZED,
            "Invalid callback token".to_string(),
        );
    }

    let (answer, summary, response_data) = parse_callback_body(&body);

    match state.grok_bot.consume_callback_atomically(
        &request_id,
        &answer,
        summary.as_deref(),
        response_data.as_ref(),
    ) {
        Ok(true) => {}
        Ok(false) => {
            return err_resp(
                StatusCode::CONFLICT,
                "Callback token was already consumed concurrently".to_string(),
            );
        }
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }

    let mut triggered_id: Option<String> = None;
    if let Some(ref target_pid) = row.record.target_persona_id {
        let bot_slug_or_name = state
            .grok_bot
            .get_bot_by_id(&row.record.bot_id)
            .ok()
            .flatten()
            .map(|b| b.slug)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| slugify(&row.record.bot_name));

        let source = format!("grok-bot:{bot_slug_or_name}");
        let trigger_payload = build_bounded_trigger_payload(
            &request_id,
            &row.record.bot_id,
            &row.record.bot_name,
            &row.record.prompt,
            &answer,
            summary.as_deref(),
            response_data.as_ref(),
            MAX_TRIGGER_PAYLOAD_BYTES,
        );
        let dedupe_key = Some(format!("grok-bot:{request_id}"));

        match crate::team::routes::trigger_persona_internal(
            &state,
            target_pid,
            "grok_bot_response".to_string(),
            source,
            Some(trigger_payload),
            dedupe_key,
        ) {
            Ok(Some(tid)) => {
                let _ = state.grok_bot.set_request_triggered_id(&request_id, &tid);
                triggered_id = Some(tid);
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!(
                    "Warning: failed to trigger persona '{target_pid}' from grok-bot callback '{request_id}': {e}"
                );
                let _ = state.grok_bot.set_request_error(&request_id, &e);
            }
        }
    }

    // Also notify any personal bots subscribed to `grok_bot.reply` (excluding an explicit target_persona_id).
    {
        let bot_slug_or_name = state
            .grok_bot
            .get_bot_by_id(&row.record.bot_id)
            .ok()
            .flatten()
            .map(|b| b.slug)
            .unwrap_or_else(|| slugify(&row.record.bot_name));
        let sub_payload = build_bounded_trigger_payload(
            &request_id,
            &row.record.bot_id,
            &row.record.bot_name,
            &row.record.prompt,
            &answer,
            summary.as_deref(),
            response_data.as_ref(),
            MAX_TRIGGER_PAYLOAD_BYTES,
        );
        state.team.dispatch_subscribed_event(
            &state,
            "grok_bot.reply",
            format!("Grok Bot ({}) replied", row.record.bot_name),
            format!("grok-bot:{bot_slug_or_name}"),
            Some(sub_payload),
            Some(&format!("grok-bot-sub:{request_id}")),
            row.record.target_persona_id.as_deref(),
        );
    }

    let updated = state
        .grok_bot
        .get_request(&request_id)
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            let mut r = row.record;
            r.status = "completed".to_string();
            r.answer = Some(answer);
            r.summary = summary;
            r.response_data = response_data;
            r.triggered_id = triggered_id.clone();
            r.completed_at = Some(Utc::now().to_rfc3339());
            r
        });

    state
        .events
        .publish(ServerEvent::GrokBotRequest(updated.clone()));
    state.grok_bot.notify_waiter(&updated);

    Json(json!({
        "ok": true,
        "request_id": request_id,
        "triggered_id": updated.triggered_id,
    }))
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_registry::AgentRegistry;
    use crate::build_app;
    use crate::db::Database;
    use crate::team::db as team_db;
    use crate::team::models::CreatePersonaReq;
    use axum::routing::post as axum_post;

    async fn spawn_test_server(
        auth_token: &str,
    ) -> (SocketAddr, AppState, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, addr.port());
        let app = build_app(state.clone(), Arc::new(auth_token.to_string()));
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (addr, state, handle)
    }

    #[test]
    fn test_extract_trycloudflare_url() {
        assert_eq!(
            extract_trycloudflare_url(
                "2026-12-16T21:00:00Z INF |  https://gentle-river-42.trycloudflare.com  |"
            ),
            Some("https://gentle-river-42.trycloudflare.com".to_string())
        );
        assert_eq!(
            extract_trycloudflare_url("Your quick Tunnel: https://Foo-Bar.trycloudflare.com/path"),
            Some("https://foo-bar.trycloudflare.com".to_string())
        );
        assert_eq!(
            extract_trycloudflare_url("Failed to connect to https://api.trycloudflare.com/tunnel"),
            None
        );
        assert_eq!(
            extract_trycloudflare_url("Visit https://example.com or https://eviltrycloudflare.com"),
            None
        );
        assert_eq!(
            extract_trycloudflare_url("https://.trycloudflare.com"),
            None
        );
    }

    #[test]
    fn test_mask_bearer_token() {
        assert_eq!(mask_bearer_token(""), "");
        assert_eq!(mask_bearer_token("   "), "");
        assert_eq!(mask_bearer_token("ab"), "••••");
        assert_eq!(mask_bearer_token("abcd"), "••••");
        assert_eq!(mask_bearer_token("secret-token-6789"), "••••6789");
    }

    #[tokio::test]
    async fn test_crud_config_and_secret_masking() {
        let (addr, _state, handle) = spawn_test_server("ui-token").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // Default config
        let cfg: GrokBotConfigResponse = client
            .get(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(cfg.tunnel_mode, "cloudflared");
        assert_eq!(cfg.custom_callback_base_url, "");
        assert!(!cfg.tunnel_running);
        assert_eq!(cfg.callback_port, 0);

        // Invalid mode rejected
        let bad_mode = client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-token")
            .json(&json!({ "tunnel_mode": "ngrok" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_mode.status(), StatusCode::BAD_REQUEST);

        // Invalid custom URL rejected
        for bad_url in [
            "http://example.com",
            "http://localhost.evil.com",
            "ftp://example.com",
        ] {
            let resp = client
                .patch(format!("{base}/api/integrations/grok-bot/config"))
                .bearer_auth("ui-token")
                .json(&json!({ "custom_callback_base_url": bad_url }))
                .send()
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::BAD_REQUEST,
                "expected {bad_url} to be rejected"
            );
        }

        // Valid custom config accepted (trailing slash trimmed)
        let cfg: GrokBotConfigResponse = client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-token")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": "https://hooks.example.com/"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(cfg.tunnel_mode, "custom");
        assert_eq!(cfg.custom_callback_base_url, "https://hooks.example.com");

        // Create bot with bearer token -> verify 201 and secret masking
        let raw_secret = "gb_live_super_secret_token_9876";
        let create_resp = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-token")
            .json(&json!({
                "name": "QA Bot",
                "role": "End-to-end QA verifier",
                "webhook_url": "https://grok.example.com/hook/qa",
                "bearer_token": raw_secret,
                "default_target_persona_id": "qa"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let raw_text = create_resp.text().await.unwrap();
        assert!(
            !raw_text.contains(raw_secret),
            "raw bearer token MUST NEVER appear in response JSON"
        );
        let bot: GrokBotView = serde_json::from_str(&raw_text).unwrap();
        assert!(bot.id.starts_with("gb_"));
        assert_eq!(bot.slug, "qa-bot");
        assert!(bot.has_bearer_token);
        assert_eq!(bot.bearer_token_preview, "••••9876");
        assert_eq!(bot.default_target_persona_id.as_deref(), Some("qa"));

        // Duplicate name auto-suffixes slug
        let bot2: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-token")
            .json(&json!({
                "name": "QA Bot",
                "webhook_url": "https://grok.example.com/hook/qa2"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(bot2.slug, "qa-bot-2");
        assert!(!bot2.has_bearer_token);
        assert_eq!(bot2.bearer_token_preview, "");

        // Duplicate explicit slug returns 409
        let dup = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-token")
            .json(&json!({
                "name": "Another",
                "slug": "qa-bot",
                "webhook_url": "https://grok.example.com/hook/dup"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(dup.status(), StatusCode::CONFLICT);

        // PATCH with empty bearer_token preserves existing secret
        let patched: GrokBotView = client
            .patch(format!("{base}/api/integrations/grok-bot/bots/{}", bot.id))
            .bearer_auth("ui-token")
            .json(&json!({
                "role": "Updated QA role",
                "bearer_token": ""
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(patched.role, "Updated QA role");
        assert!(patched.has_bearer_token);
        assert_eq!(patched.bearer_token_preview, "••••9876");

        // PATCH with clear_bearer_token: true and default_target_persona_id: null clears both
        let cleared: GrokBotView = client
            .patch(format!("{base}/api/integrations/grok-bot/bots/{}", bot.id))
            .bearer_auth("ui-token")
            .json(&json!({
                "clear_bearer_token": true,
                "default_target_persona_id": null
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(!cleared.has_bearer_token);
        assert_eq!(cleared.bearer_token_preview, "");
        assert_eq!(cleared.default_target_persona_id, None);

        // List bots contains neither raw secret
        let list_text = client
            .get(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-token")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(!list_text.contains(raw_secret));
        let bots: Vec<GrokBotView> = serde_json::from_str(&list_text).unwrap();
        assert_eq!(bots.len(), 2);

        // Delete bot
        let del: Value = client
            .delete(format!("{base}/api/integrations/grok-bot/bots/{}", bot.id))
            .bearer_auth("ui-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(del["deleted"], true);

        let del_again = client
            .delete(format!("{base}/api/integrations/grok-bot/bots/{}", bot.id))
            .bearer_auth("ui-token")
            .send()
            .await
            .unwrap();
        assert_eq!(del_again.status(), StatusCode::NOT_FOUND);

        handle.abort();
    }

    #[tokio::test]
    async fn test_ask_wait_e2e_via_dedicated_callback_listener() {
        let (addr, state, handle) = spawn_test_server("ui-token").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // Start dedicated callback-only listener on ephemeral loopback port
        let cb_port = state
            .grok_bot
            .start_callback_listener_only(state.clone())
            .await
            .unwrap();

        // Dedicated listener MUST NOT expose /api/chats, /api/settings, or /api/health
        for forbidden in ["/api/chats", "/api/settings", "/api/health"] {
            let r = client
                .get(format!("http://127.0.0.1:{cb_port}{forbidden}"))
                .send()
                .await
                .unwrap();
            assert_eq!(
                r.status(),
                StatusCode::NOT_FOUND,
                "dedicated callback listener must not serve {forbidden}"
            );
        }

        // Point config custom callback base URL at dedicated callback listener
        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-token")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": format!("http://127.0.0.1:{cb_port}")
            }))
            .send()
            .await
            .unwrap();

        // Spawn mock Grok Bot webhook server that verifies auth header and calls back
        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/webhook",
            axum_post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                assert_eq!(auth, "Bearer webhook-secret-42");
                assert_eq!(body["prompt"], "Check release readiness");
                assert_eq!(body["payload"]["env"], "staging");

                let callback_url = body["callback_url"].as_str().unwrap().to_string();
                let callback_token = body["callback_token"].as_str().unwrap().to_string();
                assert!(callback_token.starts_with("gbc_"));

                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    let cb_client = reqwest::Client::new();
                    let resp = cb_client
                        .post(&callback_url)
                        .bearer_auth(&callback_token)
                        .json(&json!({
                            "answer": "Staging checks passed across all 4 suites.",
                            "summary": "All 4 suites green",
                            "data": { "passed": 4, "failed": 0 }
                        }))
                        .send()
                        .await
                        .unwrap();
                    assert_eq!(resp.status(), StatusCode::OK);
                });

                StatusCode::ACCEPTED
            }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        // Create Grok Bot
        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-token")
            .json(&json!({
                "name": "Release QA",
                "slug": "release-qa",
                "role": "QA Gatekeeper",
                "webhook_url": format!("http://{mock_addr}/webhook"),
                "bearer_token": "webhook-secret-42"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let mut ws_rx = state.events.subscribe();

        // Ask by slug with wait: true
        let ask_resp = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/RELEASE-QA/ask"
            ))
            .bearer_auth("ui-token")
            .json(&json!({
                "prompt": "Check release readiness",
                "payload": { "env": "staging" },
                "wait": true,
                "timeout_secs": 10
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(ask_resp.status(), StatusCode::OK);
        let rec: GrokBotRequestRecord = ask_resp.json().await.unwrap();
        assert!(rec.id.starts_with("gbr_"));
        assert_eq!(rec.bot_id, bot.id);
        assert_eq!(rec.bot_name, "Release QA");
        assert_eq!(rec.status, "completed");
        assert_eq!(
            rec.answer.as_deref(),
            Some("Staging checks passed across all 4 suites.")
        );
        assert_eq!(rec.summary.as_deref(), Some("All 4 suites green"));
        assert_eq!(rec.response_data, Some(json!({ "passed": 4, "failed": 0 })));
        assert!(rec.completed_at.is_some());

        // Verify WS broadcast received completed GrokBotRequest event
        let mut saw_completed_ws = false;
        while let Ok(ev) = ws_rx.try_recv() {
            if let ServerEvent::GrokBotRequest(r) = ev {
                if r.id == rec.id && r.status == "completed" {
                    saw_completed_ws = true;
                }
            }
        }
        assert!(saw_completed_ws, "expected GrokBotRequest WS event");

        // Verify GET /requests and GET /requests/{id}
        let fetched: GrokBotRequestRecord = client
            .get(format!(
                "{base}/api/integrations/grok-bot/requests/{}",
                rec.id
            ))
            .bearer_auth("ui-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fetched.id, rec.id);
        assert_eq!(fetched.status, "completed");

        let list: Vec<GrokBotRequestRecord> = client
            .get(format!("{base}/api/integrations/grok-bot/requests?limit=10"))
            .bearer_auth("ui-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, rec.id);

        state.grok_bot.stop_tunnel().await.unwrap();
        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_callback_security_wrong_token_replay_and_expiry() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // Point callback at the main server (tests auth_middleware exemption + token check)
        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let captured: Arc<StdMutex<Vec<(String, String, String)>>> =
            Arc::new(StdMutex::new(Vec::new()));
        let captured_clone = captured.clone();

        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/hook",
            axum_post(move |Json(body): Json<Value>| {
                let cap = captured_clone.clone();
                async move {
                    cap.lock().unwrap().push((
                        body["request_id"].as_str().unwrap().to_string(),
                        body["callback_url"].as_str().unwrap().to_string(),
                        body["callback_token"].as_str().unwrap().to_string(),
                    ));
                    StatusCode::OK
                }
            }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "Security Bot",
                "webhook_url": format!("http://{mock_addr}/hook")
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        // Request 1: test missing auth, wrong token, 404, valid plain-text callback, replay -> 409
        let rec1: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Ping", "wait": false }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rec1.status, "pending");
        let (req1_id, cb1_url, tok1) = captured.lock().unwrap()[0].clone();
        assert_eq!(req1_id, rec1.id);

        // Missing Authorization header -> 401
        let no_auth = client.post(&cb1_url).body("hello").send().await.unwrap();
        assert_eq!(no_auth.status(), StatusCode::UNAUTHORIZED);

        // Wrong token -> 401 (does NOT consume token)
        let bad_tok = client
            .post(&cb1_url)
            .bearer_auth("gbc_wrong_token")
            .body("hello")
            .send()
            .await
            .unwrap();
        assert_eq!(bad_tok.status(), StatusCode::UNAUTHORIZED);

        // Unknown request_id -> 404
        let not_found = client
            .post(format!(
                "{base}/api/integrations/grok-bot/callback/gbr_does_not_exist"
            ))
            .bearer_auth(&tok1)
            .body("hello")
            .send()
            .await
            .unwrap();
        assert_eq!(not_found.status(), StatusCode::NOT_FOUND);

        // Valid token with plain UTF-8 text body -> 200 OK
        let ok_resp = client
            .post(&cb1_url)
            .bearer_auth(&tok1)
            .body("Plain text reply from Grok")
            .send()
            .await
            .unwrap();
        assert_eq!(ok_resp.status(), StatusCode::OK);
        let ok_json: Value = ok_resp.json().await.unwrap();
        assert_eq!(ok_json["ok"], true);
        assert_eq!(ok_json["request_id"], req1_id);

        let stored1 = state.grok_bot.get_request(&req1_id).unwrap().unwrap();
        assert_eq!(stored1.status, "completed");
        assert_eq!(stored1.answer.as_deref(), Some("Plain text reply from Grok"));

        // Replay same token -> 409 Conflict
        let replay = client
            .post(&cb1_url)
            .bearer_auth(&tok1)
            .body("Replay attempt")
            .send()
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::CONFLICT);

        // Request 2: concurrent replay race -> exactly one 200 and one 409
        let _rec2: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Race", "wait": false }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let (_req2_id, cb2_url, tok2) = captured.lock().unwrap()[1].clone();
        let (r_a, r_b) = tokio::join!(
            client
                .post(&cb2_url)
                .bearer_auth(&tok2)
                .json(&json!({ "response": "first" }))
                .send(),
            client
                .post(&cb2_url)
                .bearer_auth(&tok2)
                .json(&json!({ "response": "second" }))
                .send()
        );
        let mut statuses = vec![r_a.unwrap().status(), r_b.unwrap().status()];
        statuses.sort_by_key(|s| s.as_u16());
        assert_eq!(statuses, vec![StatusCode::OK, StatusCode::CONFLICT]);

        // Request 3: expired request -> 410 Gone
        let rec3: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Expire me", "wait": false }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let (req3_id, cb3_url, tok3) = captured.lock().unwrap()[2].clone();
        assert_eq!(req3_id, rec3.id);
        let past = (Utc::now() - ChronoDuration::minutes(5))
            .to_rfc3339_opts(SecondsFormat::Micros, true);
        state
            .grok_bot
            .force_request_expires_at(&req3_id, &past)
            .unwrap();

        let exp_resp = client
            .post(&cb3_url)
            .bearer_auth(&tok3)
            .json(&json!({ "answer": "Too late" }))
            .send()
            .await
            .unwrap();
        assert_eq!(exp_resp.status(), StatusCode::GONE);
        let stored3 = state.grok_bot.get_request(&req3_id).unwrap().unwrap();
        assert_eq!(stored3.status, "expired");

        // Second call on already-expired request also returns 410 Gone
        let exp_again = client
            .post(&cb3_url)
            .bearer_auth(&tok3)
            .json(&json!({ "answer": "Still too late" }))
            .send()
            .await
            .unwrap();
        assert_eq!(exp_again.status(), StatusCode::GONE);

        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_callback_auto_triggers_target_team_persona() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        // Create an internal enabled TeamPersona
        let persona = team_db::create_persona(
            &state.db,
            CreatePersonaReq {
                name: "Release Manager".to_string(),
                role: "Coordinates launches".to_string(),
                enabled: Some(true),
                runtime: Some("llm".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/pm-hook",
            axum_post(|Json(body): Json<Value>| async move {
                let callback_url = body["callback_url"].as_str().unwrap().to_string();
                let callback_token = body["callback_token"].as_str().unwrap().to_string();
                tokio::spawn(async move {
                    let cb_client = reqwest::Client::new();
                    let resp = cb_client
                        .post(&callback_url)
                        .bearer_auth(&callback_token)
                        .json(&json!({
                            "answer": "Ship v2.1 today after smoke tests.",
                            "summary": "Go for v2.1",
                            "data": { "version": "2.1.0" }
                        }))
                        .send()
                        .await
                        .unwrap();
                    assert_eq!(resp.status(), StatusCode::OK);
                });
                StatusCode::OK
            }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "Grok PM",
                "slug": "grok-pm",
                "webhook_url": format!("http://{mock_addr}/pm-hook"),
                "default_target_persona_id": persona.id
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let rec: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.slug
            ))
            .bearer_auth("ui-secret")
            .json(&json!({
                "prompt": "Should we ship v2.1?",
                "wait": true,
                "timeout_secs": 10
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        assert_eq!(rec.status, "completed");
        assert_eq!(rec.target_persona_id.as_deref(), Some(persona.id.as_str()));
        let tid = rec
            .triggered_id
            .as_deref()
            .expect("expected internal persona to be triggered");
        assert!(tid.starts_with("trg_"));

        let triggers = team_db::list_triggers(&state.db, &persona.id, 10).unwrap();
        let trg = triggers
            .iter()
            .find(|t| t.id == tid)
            .expect("expected trigger persisted in team_triggers");
        assert_eq!(trg.event, "grok_bot_response");
        assert_eq!(trg.source, "grok-bot:grok-pm");
        assert_eq!(
            trg.dedupe_key.as_deref(),
            Some(format!("grok-bot:{}", rec.id).as_str())
        );
        let payload = trg.payload.as_ref().expect("expected trigger payload");
        assert_eq!(payload["request_id"], rec.id);
        assert_eq!(payload["grok_bot_id"], bot.id);
        assert_eq!(payload["grok_bot_name"], "Grok PM");
        assert_eq!(payload["answer"], "Ship v2.1 today after smoke tests.");
        assert_eq!(payload["summary"], "Go for v2.1");
        assert_eq!(payload["data"]["version"], "2.1.0");

        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_webhook_failure_returns_502_and_agent_scope_enforced() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/fail",
            axum_post(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "upstream boom") }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "Broken Bot",
                "webhook_url": format!("http://{mock_addr}/fail")
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        // Failing webhook returns 502 with error + failed request record
        let fail_resp = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Hello", "wait": true, "timeout_secs": 5 }))
            .send()
            .await
            .unwrap();
        assert_eq!(fail_resp.status(), StatusCode::BAD_GATEWAY);
        let fail_json: Value = fail_resp.json().await.unwrap();
        assert!(fail_json["error"].as_str().unwrap().contains("500"));
        assert_eq!(fail_json["request"]["status"], "failed");
        assert!(
            state.grok_bot.inner.waiters.lock().unwrap().is_empty(),
            "waiter must be cleaned up on webhook failure"
        );

        // Agent session token enforcement through real middleware
        let agent_session = state.session_tokens.mint("chat-1", "claude", "/tmp");

        assert_eq!(
            client
                .get(format!("{base}/api/integrations/grok-bot/bots"))
                .bearer_auth(&agent_session.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            client
                .get(format!("{base}/api/integrations/grok-bot/requests"))
                .bearer_auth(&agent_session.token)
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        for (method, path) in [
            (reqwest::Method::GET, "/api/integrations/grok-bot/config"),
            (reqwest::Method::POST, "/api/integrations/grok-bot/bots"),
            (
                reqwest::Method::POST,
                "/api/integrations/grok-bot/tunnel/start",
            ),
            (
                reqwest::Method::POST,
                "/api/integrations/grok-bot/callback/gbr_1",
            ),
        ] {
            let r = client
                .request(method.clone(), format!("{base}{path}"))
                .bearer_auth(&agent_session.token)
                .send()
                .await
                .unwrap();
            assert_eq!(
                r.status(),
                StatusCode::FORBIDDEN,
                "agent session must get 403 on {method} {path}"
            );
        }

        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_self_trigger_blocked_on_ask() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route("/hook", axum_post(|| async { StatusCode::OK }));
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        // Bot whose default_target_persona_id is "pm"
        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "PM Grok",
                "slug": "pm-grok",
                "webhook_url": format!("http://{mock_addr}/hook"),
                "default_target_persona_id": "pm"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        // Mint a persona turn session token (chat_id = "team:pm")
        let pm_session = state.session_tokens.mint("team:pm", "claude", "/tmp");

        // Implicit self-trigger via default_target_persona_id -> 409 Conflict
        let r_default = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.slug
            ))
            .bearer_auth(&pm_session.token)
            .json(&json!({ "prompt": "Loop me", "wait": false }))
            .send()
            .await
            .unwrap();
        assert_eq!(r_default.status(), StatusCode::CONFLICT);

        // Explicit self-trigger via target_persona_id -> 409 Conflict
        let r_explicit = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.slug
            ))
            .bearer_auth(&pm_session.token)
            .json(&json!({
                "prompt": "Loop me explicitly",
                "target_persona_id": "pm",
                "wait": false
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(r_explicit.status(), StatusCode::CONFLICT);

        // Explicit override to null (no trigger) -> 200 OK
        let r_null = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.slug
            ))
            .bearer_auth(&pm_session.token)
            .json(&json!({
                "prompt": "Reply only",
                "target_persona_id": null,
                "wait": false
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(r_null.status(), StatusCode::OK);

        // Targeting a different persona ("qa") -> 200 OK
        let r_other = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.slug
            ))
            .bearer_auth(&pm_session.token)
            .json(&json!({
                "prompt": "Handoff to QA",
                "target_persona_id": "qa",
                "wait": false
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(r_other.status(), StatusCode::OK);

        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_trigger_rate_limit_enforced_on_callback() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        let persona = team_db::create_persona(
            &state.db,
            CreatePersonaReq {
                name: "Rate Limited".to_string(),
                role: "Ops".to_string(),
                enabled: Some(true),
                runtime: Some("llm".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        // Exhaust the 30/min trigger rate limit bucket for this persona
        for _ in 0..crate::team::runner::MAX_TRIGGERS_PER_MINUTE {
            assert!(state.team.check_and_record_trigger_rate(&persona.id));
        }

        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/hook",
            axum_post(|Json(body): Json<Value>| async move {
                let callback_url = body["callback_url"].as_str().unwrap().to_string();
                let callback_token = body["callback_token"].as_str().unwrap().to_string();
                tokio::spawn(async move {
                    let cb_client = reqwest::Client::new();
                    let resp = cb_client
                        .post(&callback_url)
                        .bearer_auth(&callback_token)
                        .json(&json!({ "answer": "Done despite rate limit" }))
                        .send()
                        .await
                        .unwrap();
                    assert_eq!(resp.status(), StatusCode::OK);
                });
                StatusCode::OK
            }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "Ops Grok",
                "webhook_url": format!("http://{mock_addr}/hook"),
                "default_target_persona_id": persona.id
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let rec: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Check ops", "wait": true, "timeout_secs": 10 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        assert_eq!(rec.status, "completed");
        assert_eq!(rec.answer.as_deref(), Some("Done despite rate limit"));
        assert_eq!(rec.triggered_id, None);
        assert!(
            rec.error
                .as_deref()
                .unwrap_or("")
                .contains("Rate limit exceeded"),
            "expected rate limit error recorded on request, got: {:?}",
            rec.error
        );
        assert!(team_db::list_triggers(&state.db, &persona.id, 10)
            .unwrap()
            .is_empty());

        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_callback_large_payload_truncated_for_persona_trigger() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        let persona = team_db::create_persona(
            &state.db,
            CreatePersonaReq {
                name: "Big Data".to_string(),
                role: "Analyst".to_string(),
                enabled: Some(true),
                runtime: Some("llm".to_string()),
                ..Default::default()
            },
        )
        .unwrap();

        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let big_answer = "A".repeat(100 * 1024);
        let big_data_blob = "D".repeat(64 * 1024);
        let big_answer_for_hook = big_answer.clone();
        let big_data_for_hook = big_data_blob.clone();

        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/hook",
            axum_post(move |Json(body): Json<Value>| {
                let ans = big_answer_for_hook.clone();
                let blob = big_data_for_hook.clone();
                async move {
                    let callback_url = body["callback_url"].as_str().unwrap().to_string();
                    let callback_token = body["callback_token"].as_str().unwrap().to_string();
                    tokio::spawn(async move {
                        let cb_client = reqwest::Client::new();
                        let resp = cb_client
                            .post(&callback_url)
                            .bearer_auth(&callback_token)
                            .json(&json!({
                                "answer": ans,
                                "summary": "Huge report",
                                "data": { "raw": blob }
                            }))
                            .send()
                            .await
                            .unwrap();
                        assert_eq!(resp.status(), StatusCode::OK);
                    });
                    StatusCode::OK
                }
            }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "Verbose Grok",
                "webhook_url": format!("http://{mock_addr}/hook"),
                "default_target_persona_id": persona.id
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let rec: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Send huge report", "wait": true, "timeout_secs": 10 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        // Full answer is preserved on the GrokBotRequestRecord
        assert_eq!(rec.status, "completed");
        assert_eq!(rec.answer.as_deref(), Some(big_answer.as_str()));

        // Persona trigger succeeded and its serialized payload stays <= 32 KiB
        let tid = rec
            .triggered_id
            .as_deref()
            .expect("expected persona trigger to succeed with truncated payload");
        let triggers = team_db::list_triggers(&state.db, &persona.id, 10).unwrap();
        let trg = triggers.iter().find(|t| t.id == tid).unwrap();
        let payload = trg.payload.as_ref().unwrap();
        let serialized_len = serde_json::to_vec(payload).unwrap().len();
        assert!(
            serialized_len <= MAX_TRIGGER_PAYLOAD_BYTES,
            "trigger payload must be <= {MAX_TRIGGER_PAYLOAD_BYTES} bytes, got {serialized_len}"
        );
        assert!(payload["answer"].as_str().unwrap().contains("truncated"));
        assert_eq!(payload["data"]["_truncated"], true);

        mock_handle.abort();
        handle.abort();
    }

    #[tokio::test]
    async fn test_stale_pending_requests_marked_expired_on_read() {
        let (addr, state, handle) = spawn_test_server("ui-secret").await;
        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        client
            .patch(format!("{base}/api/integrations/grok-bot/config"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "tunnel_mode": "custom",
                "custom_callback_base_url": base
            }))
            .send()
            .await
            .unwrap();

        let captured: Arc<StdMutex<Option<(String, String)>>> = Arc::new(StdMutex::new(None));
        let cap_clone = captured.clone();
        let mock_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mock_addr = mock_listener.local_addr().unwrap();
        let mock_app = Router::new().route(
            "/hook",
            axum_post(move |Json(body): Json<Value>| {
                let cap = cap_clone.clone();
                async move {
                    *cap.lock().unwrap() = Some((
                        body["callback_url"].as_str().unwrap().to_string(),
                        body["callback_token"].as_str().unwrap().to_string(),
                    ));
                    StatusCode::OK
                }
            }),
        );
        let mock_handle = tokio::spawn(async move {
            let _ = axum::serve(mock_listener, mock_app).await;
        });

        let bot: GrokBotView = client
            .post(format!("{base}/api/integrations/grok-bot/bots"))
            .bearer_auth("ui-secret")
            .json(&json!({
                "name": "Ghost Bot",
                "webhook_url": format!("http://{mock_addr}/hook")
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let rec: GrokBotRequestRecord = client
            .post(format!(
                "{base}/api/integrations/grok-bot/bots/{}/ask",
                bot.id
            ))
            .bearer_auth("ui-secret")
            .json(&json!({ "prompt": "Will never reply", "wait": false }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(rec.status, "pending");

        // Force expires_at into the past without ever sending a callback
        let past = (Utc::now() - ChronoDuration::minutes(5))
            .to_rfc3339_opts(SecondsFormat::Micros, true);
        state
            .grok_bot
            .force_request_expires_at(&rec.id, &past)
            .unwrap();

        // GET /requests marks it expired
        let list: Vec<GrokBotRequestRecord> = client
            .get(format!("{base}/api/integrations/grok-bot/requests"))
            .bearer_auth("ui-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, rec.id);
        assert_eq!(list[0].status, "expired");

        // GET /requests/{id} also reports expired
        let fetched: GrokBotRequestRecord = client
            .get(format!(
                "{base}/api/integrations/grok-bot/requests/{}",
                rec.id
            ))
            .bearer_auth("ui-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(fetched.status, "expired");

        // Subsequent late callback still returns 410 Gone
        let (cb_url, cb_tok) = captured.lock().unwrap().clone().unwrap();
        let late_cb = client
            .post(&cb_url)
            .bearer_auth(&cb_tok)
            .json(&json!({ "answer": "Late" }))
            .send()
            .await
            .unwrap();
        assert_eq!(late_cb.status(), StatusCode::GONE);

        mock_handle.abort();
        handle.abort();
    }
}
