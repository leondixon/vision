use crate::models::{
    AntigravityQuotaBucket, AntigravityQuotaGroup, AntigravityUsageResponse, AppSettings,
    IntegrationCheck, IntegrationsModelsResponse, IntegrationsStatusResponse, ProviderModelOption,
    ProviderModelsGroup, ProviderPermissionModeOption,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, Mutex, RwLock};

fn find_in_path(name: &str) -> Option<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let as_path = Path::new(trimmed);
    if as_path.components().count() > 1 {
        if as_path.is_file() {
            return Some(as_path.to_path_buf());
        }
        return None;
    }
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(trimmed);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn resolve_antigravity_cli(settings: &AppSettings) -> Option<PathBuf> {
    let custom = settings.antigravity_cli_path.trim();
    let bin_name = if custom.is_empty() { "agy" } else { custom };
    if let Some(p) = find_in_path(bin_name) {
        return Some(p);
    }
    let mut fallbacks = vec![
        PathBuf::from("/opt/homebrew/bin/agy"),
        PathBuf::from("/usr/local/bin/agy"),
    ];
    if let Some(home) = dirs::home_dir() {
        fallbacks.push(home.join(".local/bin/agy"));
        fallbacks.push(home.join(".antigravity/bin/agy"));
        fallbacks.push(home.join(".gemini/antigravity/bin/agy"));
    }
    fallbacks.into_iter().find(|cand| cand.is_file())
}

async fn run_version_check(bin: &Path) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let fut = cmd.output();
    let out = tokio::time::timeout(Duration::from_secs(4), fut)
        .await
        .map_err(|_| "Timed out after 4s checking CLI version".to_string())?
        .map_err(|e| format!("Failed to spawn CLI: {e}"))?;
    if out.status.success() {
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let ver = if !stdout.is_empty() { stdout } else { stderr };
        Ok(ver.lines().next().unwrap_or("ok").trim().to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            format!("CLI exited with status {}", out.status)
        } else {
            stderr
        })
    }
}

const ACP_IDLE_TIMEOUT_SECS: u64 = 300;

fn validate_explicit_working_dir(working_dir: Option<&str>) -> Result<(), String> {
    if let Some(d) = working_dir {
        let trimmed = d.trim();
        if !trimmed.is_empty() && !Path::new(trimmed).is_dir() {
            return Err(format!("Working directory does not exist: {}", trimmed));
        }
    }
    Ok(())
}

// ============================================================================
// Claude Code Integration (headless `claude -p`, billed to the signed-in Claude subscription)
// ============================================================================

const CLAUDE_MODEL_ALIASES: [(&str, &str); 4] = [
    ("fable", "Claude Fable"),
    ("opus", "Claude Opus"),
    ("sonnet", "Claude Sonnet"),
    ("haiku", "Claude Haiku"),
];

const CLAUDE_DEFAULT_EFFORT_LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub fn split_claude_model_and_effort(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    let without_prefix = trimmed.strip_prefix("claude:").unwrap_or(trimmed).trim();
    for suffix in ["-minimal", "-low", "-medium", "-high", "-xhigh", "-max"] {
        if without_prefix.len() > suffix.len()
            && without_prefix[without_prefix.len() - suffix.len()..]
                .eq_ignore_ascii_case(suffix)
        {
            let base = without_prefix[..without_prefix.len() - suffix.len()].trim();
            if !base.is_empty() {
                let eff = suffix.trim_start_matches('-').to_string();
                return (base.to_string(), Some(eff));
            }
        }
    }
    (without_prefix.to_string(), None)
}

fn format_effort_display_name(eff: &str) -> &'static str {
    match eff.trim().to_ascii_lowercase().as_str() {
        "minimal" | "min" => "Minimal",
        "low" => "Low",
        "medium" | "med" => "Medium",
        "high" => "High",
        "xhigh" | "extrahigh" => "Extra High",
        "max" | "maximum" => "Maximum",
        _ => "Medium",
    }
}

fn normalize_claude_display_name(raw_name: &str, alias: &str) -> String {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return match alias {
            "fable" => "Claude Fable".to_string(),
            "opus" => "Claude Opus".to_string(),
            "sonnet" => "Claude Sonnet".to_string(),
            "haiku" => "Claude Haiku".to_string(),
            other => other.to_string(),
        };
    }
    if trimmed.to_ascii_lowercase().starts_with("claude ") {
        trimmed.to_string()
    } else {
        format!("Claude {trimmed}")
    }
}

// The CLI prefers these over the subscription OAuth login, which would silently bill API credit.
const CLAUDE_API_BILLING_ENV_VARS: [&str; 2] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];

pub fn resolve_claude_cli(settings: &AppSettings) -> Option<PathBuf> {
    let custom = settings.claude_cli_path.trim();
    let bin_name = if custom.is_empty() { "claude" } else { custom };
    if let Some(p) = find_in_path(bin_name) {
        return Some(p);
    }
    let mut fallbacks = vec![
        PathBuf::from("/opt/homebrew/bin/claude"),
        PathBuf::from("/usr/local/bin/claude"),
    ];
    if let Some(home) = dirs::home_dir() {
        fallbacks.push(home.join(".local/bin/claude"));
        fallbacks.push(home.join(".claude/local/claude"));
    }
    fallbacks.into_iter().find(|c| c.is_file())
}

fn claude_command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    for var in CLAUDE_API_BILLING_ENV_VARS {
        cmd.env_remove(var);
    }
    cmd
}

async fn claude_auth_status(bin: &Path) -> Result<Value, String> {
    let mut cmd = claude_command(bin);
    cmd.args(["auth", "status"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(8), cmd.output())
        .await
        .map_err(|_| "Timed out after 8s running `claude auth status`".to_string())?
        .map_err(|e| format!("Failed to run `claude auth status`: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str::<Value>(stdout.trim()).map_err(|_| {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if stderr.is_empty() {
            format!("Unexpected `claude auth status` output: {}", stdout.trim())
        } else {
            stderr
        }
    })
}

pub async fn check_claude_code(settings: &AppSettings) -> IntegrationCheck {
    let unavailable = |detail: String, binary_path: Option<String>| IntegrationCheck {
        id: "claude_code".to_string(),
        name: "Claude Code".to_string(),
        available: false,
        active_transport: "none".to_string(),
        version: None,
        detail,
        binary_path,
    };

    let Some(bin) = resolve_claude_cli(settings) else {
        return unavailable(
            "Claude Code CLI (`claude`) not found. Install it and run `claude auth login` to use your Claude subscription.".to_string(),
            None,
        );
    };
    let bin_str = bin.to_string_lossy().to_string();

    let version = match run_version_check(&bin).await {
        Ok(v) => v,
        Err(e) => {
            return unavailable(
                format!("Found `claude` at {} but it failed to run: {e}", bin.display()),
                Some(bin_str),
            )
        }
    };

    let status = match claude_auth_status(&bin).await {
        Ok(s) => s,
        Err(e) => return unavailable(e, Some(bin_str)),
    };
    if !status.get("loggedIn").and_then(Value::as_bool).unwrap_or(false) {
        return unavailable(
            "Claude Code is not signed in. Run `claude auth login` with your Claude subscription account.".to_string(),
            Some(bin_str),
        );
    }

    let auth_method = status
        .get("authMethod")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let detail = if auth_method.contains("oauth") {
        "Signed in with your Claude subscription (claude -p)".to_string()
    } else {
        format!("Signed in via {auth_method} — usage may not bill to your Claude subscription")
    };

    IntegrationCheck {
        id: "claude_code".to_string(),
        name: "Claude Code".to_string(),
        available: true,
        active_transport: "cli".to_string(),
        version: Some(version),
        detail,
        binary_path: Some(bin_str),
    }
}

pub fn default_antigravity_permission_modes() -> Vec<ProviderPermissionModeOption> {
    vec![
        ProviderPermissionModeOption {
            id: "default".to_string(),
            name: "Default".to_string(),
            description: "Ask before edits and commands, per your permission settings.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "accept-edits".to_string(),
            name: "Accept edits".to_string(),
            description: "Approve file edits in the workspace without asking.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "auto".to_string(),
            name: "Auto".to_string(),
            description: "Approve edits and safe commands; ask before irreversible actions."
                .to_string(),
        },
        ProviderPermissionModeOption {
            id: "plan".to_string(),
            name: "Plan".to_string(),
            description: "Plan carefully before executing a task.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "bypass".to_string(),
            name: "Turbo".to_string(),
            description: "Auto-approve all edits and commands without asking.".to_string(),
        },
    ]
}

pub fn default_claude_permission_modes() -> Vec<ProviderPermissionModeOption> {
    vec![
        ProviderPermissionModeOption {
            id: "default".to_string(),
            name: "Default".to_string(),
            description: "Ask before edits and commands.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "acceptEdits".to_string(),
            name: "Accept edits".to_string(),
            description: "Auto-approve file edits in the workspace.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "auto".to_string(),
            name: "Auto".to_string(),
            description: "Auto-approve safe actions; ask before risky ones.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "plan".to_string(),
            name: "Plan".to_string(),
            description: "Plan carefully without making edits.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "dontAsk".to_string(),
            name: "Don't ask".to_string(),
            description: "Deny tools that would prompt instead of asking.".to_string(),
        },
        ProviderPermissionModeOption {
            id: "bypassPermissions".to_string(),
            name: "Bypass permissions".to_string(),
            description: "Skip all permission prompts.".to_string(),
        },
    ]
}

pub fn list_claude_code_models(settings: &AppSettings) -> ProviderModelsGroup {
    let configured = settings.claude_model.trim();
    let (configured_base, configured_effort) = if configured.is_empty() {
        (String::new(), None)
    } else {
        split_claude_model_and_effort(configured)
    };
    let target_default_base = if configured_base.is_empty() {
        "sonnet"
    } else {
        configured_base.as_str()
    };
    let target_default_effort = configured_effort.as_deref().unwrap_or("medium");

    let mut models: Vec<ProviderModelOption> = Vec::new();
    for (alias, base_name) in CLAUDE_MODEL_ALIASES {
        for eff in CLAUDE_DEFAULT_EFFORT_LEVELS {
            let id = format!("{alias}-{eff}");
            let is_default = target_default_base.eq_ignore_ascii_case(alias)
                && target_default_effort.eq_ignore_ascii_case(eff);
            models.push(ProviderModelOption {
                id,
                name: format!("{base_name} ({})", format_effort_display_name(eff)),
                provider: "claude_code".to_string(),
                is_default,
            });
        }
    }
    if !configured.is_empty() && !models.iter().any(|m| m.is_default) {
        models.push(ProviderModelOption {
            id: configured.to_string(),
            name: configured.to_string(),
            provider: "claude_code".to_string(),
            is_default: true,
        });
    }
    let current_model_id = models
        .iter()
        .find(|m| m.is_default)
        .map(|m| m.id.clone())
        .or_else(|| (!configured.is_empty()).then(|| configured.to_string()));
    ProviderModelsGroup {
        provider: "claude_code".to_string(),
        available: resolve_claude_cli(settings).is_some(),
        source: "static".to_string(),
        current_model_id,
        models,
        permission_modes: default_claude_permission_modes(),
        error: None,
    }
}

const CLAUDE_MINIMAL_SYSTEM_PROMPT: &str = "\
You are a direct, shell-first coding agent working inside the current workspace with only the Bash tool. \
Decide for yourself how to inspect files, search code, make edits, run builds or tests, and verify your work using standard shell commands. \
Keep tool calls focused and efficient: read only what you need, prefer clean atomic edits, and verify changes before reporting results. \
Be concise, accurate, and grounded in actual command output. Never claim a file, command, or test succeeded without checking it.";

pub fn is_frontier_claude_model(model: Option<&str>) -> bool {
    let Some(raw) = model else {
        return false;
    };
    let (base, _) = split_claude_model_and_effort(raw);
    let normalized = base.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }
    normalized.contains("opus") || normalized.contains("fable")
}

const CLAUDE_AUTOCOMPACT_TOKENS: &str = "160000";
const CLAUDE_SESSION_MAX_TURNS: u32 = 20;
const CLAUDE_SESSION_MAX_TOKENS: usize = 160_000;

#[derive(Debug, Clone)]
pub struct ClaudeSessionRequest {
    pub scope: String,
    pub history_turns: Vec<AcpHistoryTurn>,
    pub delta_suffix: Option<String>,
}

#[derive(Debug, Clone)]
struct CachedClaudeSession {
    session_id: String,
    last_seen_message_id: String,
    prefix_fingerprint: String,
    model: String,
    system_prompt_hash: String,
    cwd: String,
    minimal_mode: bool,
    permission_mode: String,
    turn_count: u32,
    live_tokens: usize,
}

static CLAUDE_SESSIONS: OnceLock<Mutex<HashMap<String, CachedClaudeSession>>> = OnceLock::new();

fn claude_sessions() -> &'static Mutex<HashMap<String, CachedClaudeSession>> {
    CLAUDE_SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScopeContextUsage {
    pub active_tokens: usize,
    pub source: String,
    pub turns: u32,
}

static LIVE_SCOPE_USAGE: OnceLock<Mutex<HashMap<String, ScopeContextUsage>>> = OnceLock::new();

fn live_scope_usage() -> &'static Mutex<HashMap<String, ScopeContextUsage>> {
    LIVE_SCOPE_USAGE.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn record_live_scope_usage(scope: &str, active_tokens: usize, source: &str, turns: u32) {
    let mut map = live_scope_usage().lock().await;
    map.insert(
        scope.to_string(),
        ScopeContextUsage {
            active_tokens,
            source: source.to_string(),
            turns,
        },
    );
}

pub async fn get_scope_context_usage(prefix: &str) -> ScopeContextUsage {
    let map = live_scope_usage().lock().await;
    map.iter()
        .filter(|(k, _)| k.as_str() == prefix || k.starts_with(prefix))
        .max_by_key(|(_, v)| v.active_tokens)
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| ScopeContextUsage {
            active_tokens: 0,
            source: "none".to_string(),
            turns: 0,
        })
}

pub fn extract_claude_session_id(v: &Value) -> Option<String> {
    v.get("session_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn build_claude_code_args_with_resume(
    system_prompt: &str,
    model: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
    resume_session_id: Option<&str>,
    stateless: bool,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["-p".to_string()];
    if stateless {
        args.push("--no-session-persistence".to_string());
    } else if let Some(sid) = resume_session_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.push("--resume".to_string());
        args.push(sid.to_string());
    }
    args.extend(
        [
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--autocompact",
            CLAUDE_AUTOCOMPACT_TOKENS,
        ]
        .iter()
        .map(|s| s.to_string()),
    );

    let (wire_model, parsed_effort) = match model.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => {
            let (base, eff) = split_claude_model_and_effort(m);
            (Some(base), eff)
        }
        None => (None, None),
    };

    if settings.claude_minimal_mode && is_frontier_claude_model(wire_model.as_deref()) {
        let trimmed = system_prompt.trim();
        let combined = if trimmed.is_empty() {
            CLAUDE_MINIMAL_SYSTEM_PROMPT.to_string()
        } else {
            format!("{CLAUDE_MINIMAL_SYSTEM_PROMPT}\n\n{trimmed}")
        };
        args.push("--system-prompt".to_string());
        args.push(combined);
        args.push("--tools".to_string());
        args.push("Bash".to_string());
        args.push("--safe-mode".to_string());
        args.push("--strict-mcp-config".to_string());
        args.push("--effort".to_string());
        args.push(parsed_effort.clone().unwrap_or_else(|| "high".to_string()));
    } else {
        args.push("--exclude-dynamic-system-prompt-sections".to_string());
        if !system_prompt.trim().is_empty() {
            args.push("--append-system-prompt".to_string());
            args.push(system_prompt.to_string());
        }
        if let Some(eff) = parsed_effort {
            args.push("--effort".to_string());
            args.push(eff);
        }
    }
    if let Some(m) = wire_model.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        args.push("--model".to_string());
        args.push(m.to_string());
    }

    let mode = crate::models::normalize_claude_permission_mode(&settings.claude_permission_mode);
    let bypass_blocked = mode == "bypassPermissions" && settings.execution_mode == "Off";
    if mode != "default" && !bypass_blocked {
        args.push("--permission-mode".to_string());
        args.push(mode);
    }

    for dir in extra_dirs.iter().map(|d| d.trim()).filter(|d| !d.is_empty()) {
        args.push("--add-dir".to_string());
        args.push(dir.to_string());
    }
    args
}

#[cfg(test)]
pub fn build_claude_code_args(
    system_prompt: &str,
    model: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
) -> Vec<String> {
    build_claude_code_args_with_resume(system_prompt, model, extra_dirs, settings, None, true)
}

/// Extracts total input token count (`input_tokens + cache_read_input_tokens +
/// cache_creation_input_tokens`) from a Claude Code `stream-json` `type == "result"` event.
/// Returns `None` if the event is not a result, lacks usage data, or totals zero.
pub fn extract_claude_result_input_tokens(v: &Value) -> Option<usize> {
    if v.get("type").and_then(Value::as_str) != Some("result") {
        return None;
    }
    let usage = v.get("usage")?.as_object()?;
    let input = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let cache_read = usage
        .get("cache_read_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_creation = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total = input
        .saturating_add(cache_read)
        .saturating_add(cache_creation);
    if total == 0 {
        None
    } else {
        usize::try_from(total).ok()
    }
}

/// Maps one `stream-json` line to text for the chat stream. `streamed_partials` tracks whether
/// partial deltas arrived, so the full `assistant` message that follows is not emitted twice.
pub fn claude_stream_line_text(
    v: &Value,
    streamed_partials: &mut bool,
    emitted_any: bool,
) -> Result<Option<String>, String> {
    match v.get("type").and_then(Value::as_str).unwrap_or("") {
        "stream_event" => {
            let Some(event) = v.get("event") else {
                return Ok(None);
            };
            match event.get("type").and_then(Value::as_str) {
                Some("content_block_start") => {
                    let block = event.get("content_block");
                    match block.and_then(|b| b.get("type")).and_then(Value::as_str) {
                        Some("tool_use") => {
                            *streamed_partials = true;
                            let name = block
                                .and_then(|b| b.get("name"))
                                .and_then(Value::as_str)
                                .unwrap_or("tool");
                            Ok(Some(format!("\n_[Using tool: {name}]_\n")))
                        }
                        _ => Ok(None),
                    }
                }
                Some("content_block_delta") => {
                    let text = event
                        .get("delta")
                        .filter(|d| d.get("type").and_then(Value::as_str) == Some("text_delta"))
                        .and_then(|d| d.get("text"))
                        .and_then(Value::as_str)
                        .filter(|t| !t.is_empty());
                    if text.is_some() {
                        *streamed_partials = true;
                    }
                    Ok(text.map(str::to_string))
                }
                _ => Ok(None),
            }
        }
        "assistant" if !*streamed_partials => {
            let mut out = String::new();
            for block in v
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => out.push_str(block.get("text").and_then(Value::as_str).unwrap_or("")),
                    Some("tool_use") => {
                        let name = block.get("name").and_then(Value::as_str).unwrap_or("tool");
                        out.push_str(&format!("\n_[Using tool: {name}]_\n"));
                    }
                    _ => {}
                }
            }
            Ok((!out.is_empty()).then_some(out))
        }
        "result" => {
            if v.get("is_error").and_then(Value::as_bool).unwrap_or(false) {
                let msg = v
                    .get("result")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Claude Code returned an error");
                return Err(msg.to_string());
            }
            if emitted_any {
                return Ok(None);
            }
            Ok(v.get("result")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_string))
        }
        _ => Ok(None),
    }
}

fn compute_claude_delta_prompt(
    cached: &CachedClaudeSession,
    req: &ClaudeSessionRequest,
) -> Option<String> {
    if cached.turn_count >= CLAUDE_SESSION_MAX_TURNS
        || cached.live_tokens >= CLAUDE_SESSION_MAX_TOKENS
    {
        return None;
    }
    compute_delta_from_history(
        &cached.last_seen_message_id,
        &cached.prefix_fingerprint,
        &req.history_turns,
        req.delta_suffix.as_deref(),
    )
}

struct ClaudeRunResult {
    session_id: Option<String>,
    live_tokens: Option<usize>,
    client_cancelled: bool,
}

struct ClaudeRunError {
    err: String,
    emitted_any: bool,
}

#[allow(clippy::too_many_arguments)]
async fn run_claude_code_once(
    bin: &Path,
    cwd: &Path,
    system_prompt: &str,
    prompt: &str,
    model: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
    resume_session_id: Option<&str>,
    stateless: bool,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<ClaudeRunResult, ClaudeRunError> {
    let mut cmd = claude_command(bin);
    cmd.args(build_claude_code_args_with_resume(
        system_prompt,
        model,
        extra_dirs,
        settings,
        resume_session_id,
        stateless,
    ))
    .current_dir(cwd)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|e| ClaudeRunError {
        err: format!("Failed to spawn Claude Code CLI ({}): {e}", bin.display()),
        emitted_any: false,
    })?;

    let mut stdin = child.stdin.take().ok_or_else(|| ClaudeRunError {
        err: "Failed to capture Claude Code stdin".to_string(),
        emitted_any: false,
    })?;
    stdin
        .write_all(prompt.as_bytes())
        .await
        .map_err(|e| ClaudeRunError {
            err: format!("Failed writing prompt to Claude Code: {e}"),
            emitted_any: false,
        })?;
    drop(stdin);

    let stdout = child.stdout.take().ok_or_else(|| ClaudeRunError {
        err: "Failed to capture Claude Code stdout".to_string(),
        emitted_any: false,
    })?;
    let stderr = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut buf = String::new();
        if let Some(se) = stderr {
            let mut reader = BufReader::new(se).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if !buf.is_empty() {
                    buf.push('\n');
                }
                buf.push_str(&line);
            }
        }
        buf
    });

    let idle = Duration::from_secs(ACP_IDLE_TIMEOUT_SECS);
    let mut lines = BufReader::new(stdout).lines();
    let mut streamed_partials = false;
    let mut emitted_any = false;
    let mut turn_error: Option<String> = None;
    let mut captured_session_id: Option<String> = None;
    let mut captured_live_tokens: Option<usize> = None;

    loop {
        let line = match tokio::time::timeout(idle, lines.next_line()).await {
            Ok(Ok(Some(l))) => l,
            Ok(Ok(None)) => break,
            Ok(Err(e)) => {
                return Err(ClaudeRunError {
                    err: format!("Failed reading Claude Code output: {e}"),
                    emitted_any,
                });
            }
            Err(_) => {
                let _ = child.kill().await;
                return Err(ClaudeRunError {
                    err: format!(
                        "Claude Code produced no output for {ACP_IDLE_TIMEOUT_SECS} seconds"
                    ),
                    emitted_any,
                });
            }
        };
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if v.get("type").and_then(Value::as_str) == Some("rate_limit_event") {
            if let Some(info) = v.get("rate_limit_info") {
                if let Some(parsed_usage) = parse_claude_rate_limit_info(info) {
                    record_claude_usage(parsed_usage).await;
                }
            }
        }
        if let Some(sid) = extract_claude_session_id(&v) {
            captured_session_id = Some(sid);
        }
        if let Some(tokens) = extract_claude_result_input_tokens(&v) {
            captured_live_tokens = Some(tokens);
        }
        match claude_stream_line_text(&v, &mut streamed_partials, emitted_any) {
            Ok(Some(text)) => {
                emitted_any = true;
                if tx.send(Ok(text)).await.is_err() {
                    let _ = child.kill().await;
                    return Ok(ClaudeRunResult {
                        session_id: captured_session_id,
                        live_tokens: captured_live_tokens,
                        client_cancelled: true,
                    });
                }
            }
            Ok(None) => {}
            Err(e) => turn_error = Some(e),
        }
    }

    let status = child.wait().await.map_err(|e| ClaudeRunError {
        err: format!("Failed waiting on Claude Code CLI: {e}"),
        emitted_any,
    })?;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = turn_error {
        return Err(ClaudeRunError { err, emitted_any });
    }
    if !status.success() {
        let stderr_text = stderr_text.trim();
        let err = if stderr_text.is_empty() {
            format!("Claude Code exited with status {status}")
        } else {
            format!("Claude Code exited with status {status}: {stderr_text}")
        };
        return Err(ClaudeRunError { err, emitted_any });
    }
    Ok(ClaudeRunResult {
        session_id: captured_session_id,
        live_tokens: captured_live_tokens,
        client_cancelled: false,
    })
}

fn effective_claude_permission_mode(settings: &AppSettings) -> String {
    let mode = crate::models::normalize_claude_permission_mode(&settings.claude_permission_mode);
    let bypass_blocked = mode == "bypassPermissions" && settings.execution_mode == "Off";
    if mode != "default" && !bypass_blocked {
        mode
    } else {
        "default".to_string()
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn stream_claude_code_with_session(
    system_prompt: &str,
    full_prompt: &str,
    model: Option<&str>,
    working_dir: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
    session_req: Option<&ClaudeSessionRequest>,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let Some(bin) = resolve_claude_cli(settings) else {
        return Err(
            "Claude Code CLI (`claude`) not found. Install it and run `claude auth login`, or set its path in Settings → AI Models."
                .to_string(),
        );
    };
    validate_explicit_working_dir(working_dir)?;
    let cwd = resolve_acp_working_dir(working_dir, settings);

    let Some(req) = session_req else {
        return run_claude_code_once(
            &bin,
            &cwd,
            system_prompt,
            full_prompt,
            model,
            extra_dirs,
            settings,
            None,
            true,
            tx,
        )
        .await
        .map(|_| ())
        .map_err(|e| e.err);
    };

    let model_key = model.map(str::trim).unwrap_or("").to_string();
    let system_prompt_hash = hash_acp_text(system_prompt.trim());
    let cwd_str = cwd.to_string_lossy().to_string();
    let minimal_mode = settings.claude_minimal_mode;
    let permission_mode = effective_claude_permission_mode(settings);

    let resume_match: Option<(String, String)> = {
        let sessions = claude_sessions().lock().await;
        sessions.get(&req.scope).and_then(|cached| {
            if cached.model == model_key
                && cached.system_prompt_hash == system_prompt_hash
                && cached.cwd == cwd_str
                && cached.minimal_mode == minimal_mode
                && cached.permission_mode == permission_mode
            {
                compute_claude_delta_prompt(cached, req)
                    .map(|delta| (cached.session_id.clone(), delta))
            } else {
                None
            }
        })
    };

    let run_res = if let Some((sid, delta_prompt)) = resume_match {
        match run_claude_code_once(
            &bin,
            &cwd,
            system_prompt,
            &delta_prompt,
            model,
            extra_dirs,
            settings,
            Some(&sid),
            false,
            tx,
        )
        .await
        {
            Ok(res) => res,
            Err(first_err) if !first_err.emitted_any => {
                claude_sessions().lock().await.remove(&req.scope);
                run_claude_code_once(
                    &bin,
                    &cwd,
                    system_prompt,
                    full_prompt,
                    model,
                    extra_dirs,
                    settings,
                    None,
                    false,
                    tx,
                )
                .await
                .map_err(|e| e.err)?
            }
            Err(first_err) => return Err(first_err.err),
        }
    } else {
        run_claude_code_once(
            &bin,
            &cwd,
            system_prompt,
            full_prompt,
            model,
            extra_dirs,
            settings,
            None,
            false,
            tx,
        )
        .await
        .map_err(|e| e.err)?
    };

    if run_res.client_cancelled {
        return Ok(());
    }

    let mut recorded_turns: u32 = 1;
    if let Some(sid) = run_res.session_id {
        if let Some(last_turn) = req.history_turns.last() {
            let fp = fingerprint_history_turns(&req.history_turns);
            let mut sessions = claude_sessions().lock().await;
            let (turn_count, live_tokens) = match sessions.get(&req.scope) {
                Some(prev) if prev.session_id == sid => (
                    prev.turn_count.saturating_add(1),
                    run_res.live_tokens.unwrap_or(prev.live_tokens),
                ),
                _ => (1, run_res.live_tokens.unwrap_or(0)),
            };
            sessions.insert(
                req.scope.clone(),
                CachedClaudeSession {
                    session_id: sid,
                    last_seen_message_id: last_turn.id.clone(),
                    prefix_fingerprint: fp,
                    model: model_key,
                    system_prompt_hash,
                    cwd: cwd_str,
                    minimal_mode,
                    permission_mode,
                    turn_count,
                    live_tokens,
                },
            );
            recorded_turns = turn_count;
        }
    }

    if let Some(tokens) = run_res.live_tokens {
        record_live_scope_usage(&req.scope, tokens, "claude_live", recorded_turns).await;
    }

    Ok(())
}

#[cfg(test)]
pub async fn stream_claude_code(
    system_prompt: &str,
    prompt: &str,
    model: Option<&str>,
    working_dir: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    stream_claude_code_with_session(
        system_prompt,
        prompt,
        model,
        working_dir,
        extra_dirs,
        settings,
        None,
        tx,
    )
    .await
}

// ============================================================================
// Antigravity Integration (4 documented transports: acp, conversation_service, cli, sdk)
// ============================================================================

async fn send_jsonrpc(stdin: &mut tokio::process::ChildStdin, msg: &Value) -> Result<(), String> {
    let mut line = serde_json::to_string(msg).map_err(|e| format!("Serialize JSON-RPC: {e}"))?;
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| format!("Write to ACP stdin failed: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Flush ACP stdin failed: {e}"))?;
    Ok(())
}

fn jsonrpc_id_matches(v: &Value, expected: u64) -> bool {
    v.get("id").and_then(|id| id.as_u64()) == Some(expected)
        || v.get("id").and_then(|id| id.as_i64()) == Some(expected as i64)
}

async fn check_antigravity_acp(settings: &AppSettings) -> Result<IntegrationCheck, String> {
    let Some(bin) = resolve_antigravity_cli(settings) else {
        return Err(
            "Antigravity CLI (`agy`) not found. Install it and run `agy acp --login` to use your subscription."
                .to_string(),
        );
    };

    let mut cmd = Command::new(&bin);
    cmd.arg("acp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn `agy acp` ({}): {e}", bin.display()))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to open `agy acp` stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture `agy acp` stdout".to_string())?;

    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false
            },
            "clientInfo": { "name": "clankers", "version": "1.0.0" }
        }
    });
    send_jsonrpc(&mut stdin, &init_req).await?;

    let mut lines = BufReader::new(stdout).lines();
    let init_resp = tokio::time::timeout(Duration::from_secs(5), async {
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                if jsonrpc_id_matches(&v, 1) {
                    return Ok(v);
                }
            }
        }
        Err("`agy acp` closed stdout before replying to initialize. Run `agy acp --login` to authenticate your subscription.".to_string())
    })
    .await
    .map_err(|_| "Timed out waiting for `agy acp` initialize handshake (5s).".to_string())??;

    drop(stdin);
    let _ = child.kill().await;

    if let Some(err) = init_resp.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("ACP initialize failed");
        return Err(format!(
            "Antigravity ACP error: {msg}. Run `agy acp --login` to authenticate your subscription."
        ));
    }

    let version = init_resp
        .get("result")
        .and_then(|r| r.get("agentInfo"))
        .and_then(|a| a.get("version"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let version = match version {
        Some(v) if !v.trim().is_empty() => Some(v),
        _ => run_version_check(&bin).await.ok(),
    };

    Ok(IntegrationCheck {
        id: "antigravity".to_string(),
        name: "Antigravity".to_string(),
        available: true,
        active_transport: "acp".to_string(),
        version,
        detail: "Antigravity ACP ready (subscription via agy acp)".to_string(),
        binary_path: Some(bin.to_string_lossy().to_string()),
    })
}

async fn read_acp_response(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    expected_id: u64,
    timeout: Duration,
) -> Result<Value, String> {
    tokio::time::timeout(timeout, async {
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if jsonrpc_id_matches(&v, expected_id) {
                return Ok(v);
            }
        }
        Err("Antigravity ACP process ended unexpectedly".to_string())
    })
    .await
    .map_err(|_| format!("Timed out waiting for ACP response (id={expected_id})"))?
}

pub async fn check_antigravity(settings: &AppSettings) -> IntegrationCheck {
    match check_antigravity_acp(settings).await {
        Ok(c) => c,
        Err(detail) => IntegrationCheck {
            id: "antigravity".to_string(),
            name: "Antigravity".to_string(),
            available: false,
            active_transport: "none".to_string(),
            version: None,
            detail,
            binary_path: None,
        },
    }
}

#[allow(dead_code)]
fn find_matching_acp_model_id(arr: &[Value], desired: &str) -> Option<String> {
    let desired_trimmed = desired.trim();
    if desired_trimmed.is_empty() {
        return None;
    }
    let desired_lower = desired_trimmed.to_lowercase();
    arr.iter()
        .filter_map(|item| item.get("modelId").and_then(|id| id.as_str()))
        .find(|id| id.eq_ignore_ascii_case(desired_trimmed))
        .or_else(|| {
            arr.iter()
                .find(|item| {
                    item.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| n.eq_ignore_ascii_case(desired_trimmed))
                        .unwrap_or(false)
                })
                .and_then(|item| item.get("modelId").and_then(|id| id.as_str()))
        })
        .or_else(|| {
            arr.iter()
                .filter_map(|item| item.get("modelId").and_then(|id| id.as_str()))
                .find(|id| id.to_lowercase().contains(&desired_lower))
        })
        .or_else(|| {
            arr.iter()
                .find(|item| {
                    item.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| n.to_lowercase().contains(&desired_lower))
                        .unwrap_or(false)
                })
                .and_then(|item| item.get("modelId").and_then(|id| id.as_str()))
        })
        .map(str::to_string)
}

#[allow(dead_code)]
fn match_acp_available_model(session_resp: &Value, desired: &str) -> Option<String> {
    let desired_trimmed = desired.trim();
    if desired_trimmed.is_empty() {
        return None;
    }
    let models_obj = session_resp.get("result").and_then(|r| r.get("models"))?;
    let arr = models_obj
        .get("availableModels")
        .and_then(|a| a.as_array())?;
    if arr.is_empty() {
        return None;
    }

    let desired_lower = desired_trimmed.to_lowercase();
    let matched = find_matching_acp_model_id(arr, desired_trimmed).or_else(|| {
        match desired_lower.as_str() {
            "pro" => find_matching_acp_model_id(arr, "neon"),
            "flash" | "flash_lite" | "flash-lite" => find_matching_acp_model_id(arr, "helium")
                .or_else(|| find_matching_acp_model_id(arr, "hydrogen")),
            _ => None,
        }
    })?;

    if let Some(cur) = models_obj
        .get("currentModelId")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if cur.eq_ignore_ascii_case(&matched) {
            return None;
        }
    }

    Some(matched)
}

#[allow(dead_code)]
fn extract_acp_chunk_texts(content: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(obj) = content.as_object() {
        if let Some(text) = obj.get("text").and_then(|t| t.as_str()) {
            if !text.is_empty() {
                out.push(text.to_string());
            }
        }
    } else if let Some(arr) = content.as_array() {
        for item in arr {
            if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                if !text.is_empty() {
                    out.push(text.to_string());
                }
            }
        }
    }
    out
}

async fn send_acp_jsonrpc(
    stdin: &mut tokio::process::ChildStdin,
    payload: &Value,
) -> Result<(), String> {
    let mut line = serde_json::to_string(payload).map_err(|e| format!("JSON encode error: {e}"))?;
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| format!("Failed writing to `agy acp` stdin: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed flushing `agy acp` stdin: {e}"))?;
    Ok(())
}

// ============================================================================
// Warm `agy acp` Process Pool & Reusable Sessions
// ============================================================================

const MAX_IDLE_ACP_WORKERS: usize = 6;
const IDLE_ACP_WORKER_TTL: Duration = Duration::from_secs(15 * 60);
#[allow(dead_code)]
const MAX_SESSIONS_PER_WORKER: usize = 32;
#[allow(dead_code)]
const ACP_SESSION_MAX_TURNS: u32 = 20;
#[allow(dead_code)]
const ACP_SESSION_MAX_ESTIMATED_TOKENS: usize = 160_000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AcpPoolKey {
    bin_path: PathBuf,
    cwd: PathBuf,
    perm_mode: String,
    skip_permissions: bool,
    agent: String,
    minimal_customizations: bool,
    sorted_extra_dirs: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AcpSessionKey {
    pub scope: String,
    pub model: String,
    pub system_prompt_hash: String,
    pub cwd: String,
    pub perm_mode: String,
    pub agent: String,
    pub minimal_customizations: bool,
}

#[derive(Debug, Clone)]
pub struct AcpHistoryTurn {
    pub id: String,
    pub formatted: String,
    pub is_self_assistant: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AcpSessionRequest {
    pub key: AcpSessionKey,
    pub history_turns: Vec<AcpHistoryTurn>,
    pub delta_suffix: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct CachedAcpSession {
    session_id: String,
    last_seen_message_id: String,
    prefix_fingerprint: String,
    last_used: Instant,
    turn_count: u32,
    estimated_tokens: usize,
}

#[allow(dead_code)]
struct AcpWorker {
    child: tokio::process::Child,
    stdin: tokio::process::ChildStdin,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    stderr_lines: Arc<std::sync::Mutex<VecDeque<String>>>,
    supports_sys_append: bool,
    next_rpc_id: u64,
    last_used: Instant,
    sessions: HashMap<AcpSessionKey, CachedAcpSession>,
}

#[allow(dead_code)]
impl AcpWorker {
    fn alloc_rpc_id(&mut self) -> u64 {
        let id = self.next_rpc_id;
        self.next_rpc_id += 1;
        id
    }

    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn clear_stderr(&self) {
        if let Ok(mut guard) = self.stderr_lines.lock() {
            guard.clear();
        }
    }

    fn recent_stderr(&self) -> String {
        self.stderr_lines
            .lock()
            .map(|guard| guard.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    async fn record_session(
        &mut self,
        key: AcpSessionKey,
        session_id: String,
        last_seen_message_id: String,
        prefix_fingerprint: String,
        prompt_chars: usize,
        response_chars: usize,
    ) {
        let scope = key.scope.clone();
        let turn_tokens = (prompt_chars + response_chars) / 4;
        let (turn_count, estimated_tokens) = match self.sessions.get(&key) {
            Some(prev) if prev.session_id == session_id => (
                prev.turn_count.saturating_add(1),
                prev.estimated_tokens.saturating_add(turn_tokens),
            ),
            _ => (1, turn_tokens),
        };
        // Evict stale entries for the same scope (e.g., after model/system-prompt switch).
        self.sessions
            .retain(|k, _| k == &key || k.scope != key.scope);
        self.sessions.insert(
            key,
            CachedAcpSession {
                session_id,
                last_seen_message_id,
                prefix_fingerprint,
                last_used: Instant::now(),
                turn_count,
                estimated_tokens,
            },
        );
        while self.sessions.len() > MAX_SESSIONS_PER_WORKER {
            if let Some(oldest_key) = self
                .sessions
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
            {
                self.sessions.remove(&oldest_key);
            } else {
                break;
            }
        }
        record_live_scope_usage(&scope, estimated_tokens, "acp_estimated", turn_count).await;
    }
}

struct IdleAcpWorker {
    key: AcpPoolKey,
    worker: AcpWorker,
}

#[derive(Default)]
struct AcpPool {
    idle: Vec<IdleAcpWorker>,
}

impl AcpPool {
    fn prune_expired_and_dead(&mut self) -> Vec<AcpWorker> {
        let mut evicted = Vec::new();
        let mut i = 0;
        while i < self.idle.len() {
            let expired = self.idle[i].worker.last_used.elapsed() >= IDLE_ACP_WORKER_TTL;
            let dead = !self.idle[i].worker.is_alive();
            if expired || dead {
                evicted.push(self.idle.swap_remove(i).worker);
            } else {
                i += 1;
            }
        }
        evicted
    }

    #[allow(dead_code)]
    fn lease(
        &mut self,
        pool_key: &AcpPoolKey,
        session_key: Option<&AcpSessionKey>,
    ) -> (Option<AcpWorker>, Vec<AcpWorker>) {
        let evicted = self.prune_expired_and_dead();

        if let Some(sk) = session_key {
            if let Some(idx) = self
                .idle
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.key == *pool_key && entry.worker.sessions.contains_key(sk))
                .max_by_key(|(_, entry)| entry.worker.last_used)
                .map(|(idx, _)| idx)
            {
                return (Some(self.idle.swap_remove(idx).worker), evicted);
            }
        }

        if let Some(idx) = self
            .idle
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.key == *pool_key)
            .max_by_key(|(_, entry)| entry.worker.last_used)
            .map(|(idx, _)| idx)
        {
            return (Some(self.idle.swap_remove(idx).worker), evicted);
        }

        (None, evicted)
    }

    fn release(&mut self, pool_key: AcpPoolKey, mut worker: AcpWorker) -> Vec<AcpWorker> {
        let mut evicted = self.prune_expired_and_dead();
        if !worker.is_alive() {
            evicted.push(worker);
            return evicted;
        }
        worker.last_used = Instant::now();
        self.idle.push(IdleAcpWorker {
            key: pool_key,
            worker,
        });

        while self.idle.len() > MAX_IDLE_ACP_WORKERS {
            if let Some((oldest_idx, _)) = self
                .idle
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.worker.last_used)
            {
                evicted.push(self.idle.swap_remove(oldest_idx).worker);
            } else {
                break;
            }
        }
        evicted
    }
}

fn acp_pool() -> &'static Mutex<AcpPool> {
    static POOL: OnceLock<Mutex<AcpPool>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(AcpPool::default()))
}

pub async fn evict_acp_sessions_by_scope_prefix(prefix: &str) -> usize {
    let mut evicted = 0usize;
    {
        let mut pool = acp_pool().lock().await;
        for entry in &mut pool.idle {
            let before = entry.worker.sessions.len();
            entry
                .worker
                .sessions
                .retain(|k, _| !(k.scope == prefix || k.scope.starts_with(prefix)));
            evicted += before - entry.worker.sessions.len();
        }
    }
    {
        let mut sessions = claude_sessions().lock().await;
        let before = sessions.len();
        sessions.retain(|k, _| !(k == prefix || k.starts_with(prefix)));
        evicted += before - sessions.len();
    }
    {
        let mut usage = live_scope_usage().lock().await;
        usage.retain(|k, _| !(k == prefix || k.starts_with(prefix)));
    }
    evicted
}

/// Drops idle prewarmed `agy acp` workers (e.g. after updating `agy`) so subsequent turns
/// spawn the newly updated binary.
pub async fn evict_idle_acp_workers() -> usize {
    let mut pool = acp_pool().lock().await;
    let count = pool.idle.len();
    pool.idle.clear();
    count
}

pub fn hash_acp_text(input: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, input.as_bytes());
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", byte);
    }
    hex
}

pub fn resolve_acp_working_dir(working_dir: Option<&str>, settings: &AppSettings) -> PathBuf {
    if let Some(explicit) = working_dir.map(str::trim).filter(|s| !s.is_empty()) {
        PathBuf::from(explicit)
    } else if !settings.antigravity_working_dir.trim().is_empty()
        && Path::new(settings.antigravity_working_dir.trim()).is_dir()
    {
        PathBuf::from(settings.antigravity_working_dir.trim())
    } else {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    }
}

#[allow(dead_code)]
pub fn build_acp_session_key(
    scope: impl Into<String>,
    model_override: Option<&str>,
    system_prompt: &str,
    working_dir: Option<&str>,
    settings: &AppSettings,
) -> AcpSessionKey {
    let cwd = resolve_acp_working_dir(working_dir, settings)
        .to_string_lossy()
        .to_string();
    let perm_mode =
        crate::models::normalize_antigravity_permission_mode(&settings.antigravity_permission_mode);
    let model = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(settings.antigravity_model.trim())
        .to_string();
    AcpSessionKey {
        scope: scope.into(),
        model,
        system_prompt_hash: hash_acp_text(system_prompt.trim()),
        cwd,
        perm_mode,
        agent: settings.antigravity_agent.trim().to_string(),
        minimal_customizations: settings.antigravity_minimal_customizations,
    }
}

fn fingerprint_history_turns(turns: &[AcpHistoryTurn]) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    for t in turns {
        let id_bytes = t.id.as_bytes();
        ctx.update(&(id_bytes.len() as u64).to_le_bytes());
        ctx.update(id_bytes);
        ctx.update(&[u8::from(t.is_self_assistant)]);
        let fmt_bytes = t.formatted.as_bytes();
        ctx.update(&(fmt_bytes.len() as u64).to_le_bytes());
        ctx.update(fmt_bytes);
    }
    let digest = ctx.finish();
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{:02x}", byte);
    }
    hex
}

fn compute_delta_from_history(
    last_seen_message_id: &str,
    prefix_fingerprint: &str,
    history_turns: &[AcpHistoryTurn],
    delta_suffix: Option<&str>,
) -> Option<String> {
    if last_seen_message_id.is_empty() || history_turns.is_empty() {
        return None;
    }
    let idx = history_turns
        .iter()
        .rposition(|t| t.id == last_seen_message_id)?;

    let prefix_fp = fingerprint_history_turns(&history_turns[..=idx]);
    if prefix_fp != prefix_fingerprint {
        return None;
    }

    // Skip leading self-assistant reply produced by the prior turn (already in live session context).
    // Empty tail (e.g. regenerate) or no non-self delta turns returns None -> fresh session.
    let tail = &history_turns[idx + 1..];
    let delta_turns: Vec<&AcpHistoryTurn> =
        tail.iter().skip_while(|t| t.is_self_assistant).collect();
    if delta_turns.is_empty() {
        return None;
    }

    let mut parts: Vec<&str> = delta_turns
        .iter()
        .map(|t| t.formatted.as_str().trim())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return None;
    }
    if let Some(suffix) = delta_suffix.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(suffix);
    }
    Some(parts.join("\n\n"))
}

#[allow(dead_code)]
fn compute_delta_prompt(cached: &CachedAcpSession, req: &AcpSessionRequest) -> Option<String> {
    if cached.turn_count >= ACP_SESSION_MAX_TURNS
        || cached.estimated_tokens >= ACP_SESSION_MAX_ESTIMATED_TOKENS
    {
        return None;
    }
    compute_delta_from_history(
        &cached.last_seen_message_id,
        &cached.prefix_fingerprint,
        &req.history_turns,
        req.delta_suffix.as_deref(),
    )
}

#[allow(dead_code)]
async fn kill_acp_worker(mut worker: AcpWorker) {
    drop(worker.stdin);
    let _ = worker.child.kill().await;
    let _ = tokio::time::timeout(Duration::from_secs(1), worker.child.wait()).await;
}

#[allow(dead_code)]
async fn lease_acp_worker(
    pool_key: &AcpPoolKey,
    session_key: Option<&AcpSessionKey>,
) -> Option<AcpWorker> {
    let (worker, evicted) = {
        let mut pool = acp_pool().lock().await;
        pool.lease(pool_key, session_key)
    };
    drop(evicted);
    worker
}

async fn release_acp_worker(pool_key: AcpPoolKey, worker: AcpWorker) {
    let evicted = {
        let mut pool = acp_pool().lock().await;
        pool.release(pool_key, worker)
    };
    drop(evicted);
}

fn build_acp_spawn_args(pool_key: &AcpPoolKey) -> Vec<std::ffi::OsString> {
    let mut args = vec![std::ffi::OsString::from("acp")];
    if pool_key.skip_permissions {
        args.push(std::ffi::OsString::from("--dangerously-skip-permissions"));
    }
    if !pool_key.agent.is_empty() {
        args.push(std::ffi::OsString::from("--agent"));
        args.push(std::ffi::OsString::from(&pool_key.agent));
    }
    if pool_key.minimal_customizations {
        args.push(std::ffi::OsString::from(
            "--include-default-customizations=false",
        ));
    }
    for dir in &pool_key.sorted_extra_dirs {
        args.push(std::ffi::OsString::from("--add-dir"));
        args.push(dir.as_os_str().to_os_string());
    }
    args
}

async fn spawn_acp_worker(pool_key: &AcpPoolKey) -> Result<AcpWorker, String> {
    let mut cmd = Command::new(&pool_key.bin_path);
    cmd.args(build_acp_spawn_args(pool_key));
    cmd.current_dir(&pool_key.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "Failed to spawn `agy acp` ({}): {e}",
            pool_key.bin_path.display()
        )
    })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to capture `agy acp` stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture `agy acp` stdout".to_string())?;
    let stderr = child.stderr.take();

    let stderr_lines = Arc::new(std::sync::Mutex::new(VecDeque::with_capacity(64)));
    let stderr_sink = Arc::clone(&stderr_lines);
    if let Some(se) = stderr {
        tokio::spawn(async move {
            let mut reader = BufReader::new(se).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if let Ok(mut guard) = stderr_sink.lock() {
                    if guard.len() >= 64 {
                        guard.pop_front();
                    }
                    guard.push_back(line);
                }
            }
        });
    }

    let mut lines = BufReader::new(stdout).lines();

    // 1. initialize (once per warm worker lifetime)
    send_acp_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": { "name": "clankers", "version": "1.0.0" }
            }
        }),
    )
    .await?;

    let init_resp = match read_acp_response(&mut lines, 1, Duration::from_secs(15)).await {
        Ok(v) => v,
        Err(e) => {
            let _ = child.kill().await;
            return Err(e);
        }
    };
    if let Some(err) = init_resp.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("ACP initialize failed");
        let _ = child.kill().await;
        return Err(format!("ACP initialize failed: {msg}"));
    }

    let supports_sys_append = init_resp
        .pointer("/result/agentCapabilities/_meta/antigravity/systemPrompt/append")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Ok(AcpWorker {
        child,
        stdin,
        lines,
        stderr_lines,
        supports_sys_append,
        next_rpc_id: 2,
        last_used: Instant::now(),
        sessions: HashMap::new(),
    })
}

#[allow(dead_code)]
enum AcpTurnOutcome {
    Completed {
        worker: Box<AcpWorker>,
        session_id: String,
        prompt_chars: usize,
        response_chars: usize,
    },
    ClientCancelled,
    Failed {
        err: String,
        emitted_any_chunk: bool,
        reused_session: bool,
        retryable: bool,
    },
}

#[allow(dead_code, clippy::too_many_arguments)]
async fn run_acp_turn(
    mut worker: AcpWorker,
    pool_key: &AcpPoolKey,
    system_prompt: &str,
    full_prompt: &str,
    desired_model: &str,
    execution_mode_off: bool,
    session_request: Option<&AcpSessionRequest>,
    allow_cached_session: bool,
    tx: &mpsc::Sender<Result<String, String>>,
) -> AcpTurnOutcome {
    worker.clear_stderr();

    let mut reused_session = false;
    let cached_match = if allow_cached_session {
        session_request.and_then(|req| {
            worker.sessions.get(&req.key).and_then(|cached| {
                compute_delta_prompt(cached, req)
                    .map(|delta| (cached.session_id.clone(), delta))
            })
        })
    } else {
        None
    };

    let (session_id, prompt_to_send) = if let Some((sid, delta_prompt)) = cached_match {
        reused_session = true;
        (sid, delta_prompt)
    } else {
        if let Some(req) = session_request {
            worker.sessions.retain(|k, _| k.scope != req.key.scope);
        }

        let sys_trimmed = system_prompt.trim();
        let cwd_str = pool_key.cwd.to_string_lossy().to_string();

        // 2. session/new (with native systemPrompt.append when advertised by agy acp)
        let mut session_params = json!({
            "cwd": cwd_str,
            "mcpServers": []
        });
        if worker.supports_sys_append && !sys_trimmed.is_empty() {
            session_params["_meta"] = json!({
                "antigravity": {
                    "systemPrompt": {
                        "append": sys_trimmed
                    }
                }
            });
        }
        let session_new_id = worker.alloc_rpc_id();
        if let Err(err) = send_acp_jsonrpc(
            &mut worker.stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": session_new_id,
                "method": "session/new",
                "params": session_params
            }),
        )
        .await
        {
            kill_acp_worker(worker).await;
            return AcpTurnOutcome::Failed {
                err,
                emitted_any_chunk: false,
                reused_session: false,
                retryable: true,
            };
        }

        let session_resp =
            match read_acp_response(&mut worker.lines, session_new_id, Duration::from_secs(15))
                .await
            {
                Ok(v) => v,
                Err(err) => {
                    let stderr_text = worker.recent_stderr();
                    kill_acp_worker(worker).await;
                    let detail = stderr_text.trim();
                    let full_err = if detail.is_empty() {
                        err
                    } else {
                        format!("{err}: {detail}")
                    };
                    return AcpTurnOutcome::Failed {
                        err: full_err,
                        emitted_any_chunk: false,
                        reused_session: false,
                        retryable: true,
                    };
                }
            };

        if let Some(err) = session_resp.get("error") {
            let msg = err
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("ACP session/new failed");
            kill_acp_worker(worker).await;
            return AcpTurnOutcome::Failed {
                err: format!(
                    "ACP session/new failed: {msg}. Ensure you are signed in via `agy acp --login`."
                ),
                emitted_any_chunk: false,
                reused_session: false,
                retryable: true,
            };
        }

        let Some(session_id) = session_resp
            .get("result")
            .and_then(|r| r.get("sessionId"))
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            kill_acp_worker(worker).await;
            return AcpTurnOutcome::Failed {
                err: "ACP session/new did not return a sessionId".to_string(),
                emitted_any_chunk: false,
                reused_session: false,
                retryable: true,
            };
        };

        // 2b. Best-effort session/set_mode (mirrors Claude Code --permission-mode)
        if matches!(pool_key.perm_mode.as_str(), "accept-edits" | "auto" | "plan") {
            let set_mode_id = worker.alloc_rpc_id();
            if send_acp_jsonrpc(
                &mut worker.stdin,
                &json!({
                    "jsonrpc": "2.0",
                    "id": set_mode_id,
                    "method": "session/set_mode",
                    "params": {
                        "sessionId": session_id,
                        "modeId": pool_key.perm_mode
                    }
                }),
            )
            .await
            .is_ok()
            {
                let _ =
                    read_acp_response(&mut worker.lines, set_mode_id, Duration::from_secs(5)).await;
            }
        }

        // 2c. Best-effort session/set_model
        if let Some(model_id) = match_acp_available_model(&session_resp, desired_model) {
            let set_model_id = worker.alloc_rpc_id();
            if send_acp_jsonrpc(
                &mut worker.stdin,
                &json!({
                    "jsonrpc": "2.0",
                    "id": set_model_id,
                    "method": "session/set_model",
                    "params": {
                        "sessionId": session_id,
                        "modelId": model_id
                    }
                }),
            )
            .await
            .is_ok()
            {
                let _ =
                    read_acp_response(&mut worker.lines, set_model_id, Duration::from_secs(5))
                        .await;
            }
        }

        let combined_prompt = if worker.supports_sys_append || sys_trimmed.is_empty() {
            full_prompt.trim().to_string()
        } else {
            format!("{}\n\n{}", sys_trimmed, full_prompt.trim())
        };
        (session_id, combined_prompt)
    };

    // 3. session/prompt
    let prompt_rpc_id = worker.alloc_rpc_id();
    if let Err(err) = send_acp_jsonrpc(
        &mut worker.stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": prompt_to_send }]
            }
        }),
    )
    .await
    {
        kill_acp_worker(worker).await;
        return AcpTurnOutcome::Failed {
            err,
            emitted_any_chunk: false,
            reused_session,
            retryable: true,
        };
    }

    let mut prompt_err: Option<String> = None;
    let mut timed_out = false;
    let mut got_prompt_response = false;
    let mut emitted_any_chunk = false;
    let mut response_chars: usize = 0;
    let mut in_thinking_block = false;
    let mut seen_tool_calls: HashSet<String> = HashSet::new();
    let mut idle_deadline =
        tokio::time::Instant::now() + Duration::from_secs(ACP_IDLE_TIMEOUT_SECS);

    loop {
        let line_opt = tokio::select! {
            _ = tx.closed() => {
                kill_acp_worker(worker).await;
                return AcpTurnOutcome::ClientCancelled;
            }
            res = worker.lines.next_line() => {
                match res {
                    Ok(opt) => opt,
                    Err(e) => {
                        prompt_err = Some(format!("ACP stdout read error: {e}"));
                        break;
                    }
                }
            }
            _ = tokio::time::sleep_until(idle_deadline) => {
                timed_out = true;
                prompt_err = Some(format!(
                    "Timed out waiting for Antigravity ACP activity (idle {ACP_IDLE_TIMEOUT_SECS}s)"
                ));
                break;
            }
        };

        let Some(line) = line_opt else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        idle_deadline = tokio::time::Instant::now() + Duration::from_secs(ACP_IDLE_TIMEOUT_SECS);
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        if jsonrpc_id_matches(&v, prompt_rpc_id) && v.get("method").is_none() {
            got_prompt_response = true;
            if let Some(err) = v.get("error") {
                let msg = err
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("ACP session/prompt failed");
                prompt_err = Some(msg.to_string());
            }
            break;
        }

        let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
        if method == "session/update" {
            let update_sid = v
                .get("params")
                .and_then(|p| p.get("sessionId"))
                .and_then(|s| s.as_str());
            if let Some(sid) = update_sid {
                if sid != session_id {
                    continue;
                }
            }
            if let Some(update) = v.get("params").and_then(|p| p.get("update")) {
                let kind = update
                    .get("sessionUpdate")
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                match kind {
                    "agent_message_chunk" => {
                        in_thinking_block = false;
                        if let Some(content) = update.get("content") {
                            for text in extract_acp_chunk_texts(content) {
                                emitted_any_chunk = true;
                                response_chars = response_chars.saturating_add(text.len());
                                if tx.send(Ok(text)).await.is_err() {
                                    kill_acp_worker(worker).await;
                                    return AcpTurnOutcome::ClientCancelled;
                                }
                            }
                        }
                    }
                    "agent_thought_chunk" => {
                        if !in_thinking_block {
                            in_thinking_block = true;
                            emitted_any_chunk = true;
                            if tx.send(Ok("\n_[Thinking...]_\n".to_string())).await.is_err() {
                                kill_acp_worker(worker).await;
                                return AcpTurnOutcome::ClientCancelled;
                            }
                        }
                    }
                    "tool_call" => {
                        in_thinking_block = false;
                        let raw_title = update
                            .get("title")
                            .and_then(|t| t.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .or_else(|| {
                                update
                                    .get("kind")
                                    .and_then(|k| k.as_str())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                            })
                            .unwrap_or("tool");
                        let first_line = raw_title
                            .lines()
                            .map(str::trim)
                            .find(|l| !l.is_empty())
                            .unwrap_or("tool");
                        let collapsed: String = first_line
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .replace(']', ")");
                        let title: String = if collapsed.chars().count() > 80 {
                            let cut: String = collapsed.chars().take(79).collect();
                            format!("{}…", cut.trim_end())
                        } else {
                            collapsed
                        };
                        let dedup_key = update
                            .get("toolCallId")
                            .and_then(|id| id.as_str())
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("title:{title}:{}", seen_tool_calls.len()));
                        if seen_tool_calls.insert(dedup_key) {
                            emitted_any_chunk = true;
                            if tx
                                .send(Ok(format!("\n_[Using tool: {}]_\n", title)))
                                .await
                                .is_err()
                            {
                                kill_acp_worker(worker).await;
                                return AcpTurnOutcome::ClientCancelled;
                            }
                        }
                    }
                    _ => {}
                }
            }
            continue;
        }

        // Agent-initiated JSON-RPC request
        if let Some(rpc_req_id) = v.get("id") {
            if !method.is_empty() {
                if method == "session/request_permission" {
                    let outcome_val = if execution_mode_off {
                        json!({ "outcome": "cancelled" })
                    } else {
                        let options = v
                            .get("params")
                            .and_then(|p| p.get("options"))
                            .and_then(|o| o.as_array());
                        let chosen = options.and_then(|arr| {
                            arr.iter()
                                .find(|item| {
                                    item.get("kind").and_then(|k| k.as_str()) == Some("allow_once")
                                })
                                .or_else(|| {
                                    arr.iter().find(|item| {
                                        item.get("kind").and_then(|k| k.as_str())
                                            == Some("allow_always")
                                    })
                                })
                                .or_else(|| arr.first())
                                .and_then(|item| item.get("optionId").and_then(|id| id.as_str()))
                        });
                        if let Some(opt_id) = chosen {
                            json!({ "outcome": "selected", "optionId": opt_id })
                        } else {
                            json!({ "outcome": "cancelled" })
                        }
                    };
                    let _ = send_acp_jsonrpc(
                        &mut worker.stdin,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": rpc_req_id,
                            "result": { "outcome": outcome_val }
                        }),
                    )
                    .await;
                } else {
                    let _ = send_acp_jsonrpc(
                        &mut worker.stdin,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": rpc_req_id,
                            "error": { "code": -32601, "message": "Method not supported by client" }
                        }),
                    )
                    .await;
                }
            }
        }
    }

    if let Some(err) = prompt_err {
        kill_acp_worker(worker).await;
        return AcpTurnOutcome::Failed {
            err,
            emitted_any_chunk,
            reused_session,
            retryable: !timed_out,
        };
    }

    if !got_prompt_response {
        let status = tokio::time::timeout(Duration::from_millis(500), worker.child.wait())
            .await
            .ok()
            .and_then(|r| r.ok());
        let stderr_text = worker.recent_stderr();
        kill_acp_worker(worker).await;
        let detail = stderr_text.trim();
        let err = if let Some(st) = status {
            if !st.success() {
                if !detail.is_empty() {
                    format!("Antigravity ACP failed: {detail}")
                } else {
                    format!("Antigravity ACP exited with status {st}")
                }
            } else {
                "Antigravity ACP process ended unexpectedly".to_string()
            }
        } else if !detail.is_empty() {
            format!("Antigravity ACP failed: {detail}")
        } else {
            "Antigravity ACP process ended unexpectedly".to_string()
        };
        return AcpTurnOutcome::Failed {
            err,
            emitted_any_chunk,
            reused_session,
            retryable: true,
        };
    }

    AcpTurnOutcome::Completed {
        worker: Box::new(worker),
        session_id,
        prompt_chars: prompt_to_send.len(),
        response_chars,
    }
}

/// Streams a response from Antigravity via the warm `agy acp` process pool,
/// optionally reusing a live cached ACP session and sending only delta turns.
#[allow(dead_code, clippy::too_many_arguments)]
pub async fn stream_antigravity_acp_with_session(
    system_prompt: &str,
    full_prompt: &str,
    model_override: Option<&str>,
    working_dir: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
    session_request: Option<&AcpSessionRequest>,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let Some(bin) = resolve_antigravity_cli(settings) else {
        return Err(
            "Antigravity CLI (`agy`) not found. Install Antigravity CLI and run `agy acp --login`."
                .to_string(),
        );
    };

    validate_explicit_working_dir(working_dir)?;

    let cwd = resolve_acp_working_dir(working_dir, settings);
    let perm_mode =
        crate::models::normalize_antigravity_permission_mode(&settings.antigravity_permission_mode);
    let execution_mode_off = settings.execution_mode == "Off";
    let skip_permissions = perm_mode == "bypass" && !execution_mode_off;

    let mut added_dirs: HashSet<PathBuf> = HashSet::new();
    added_dirs.insert(cwd.clone());
    let mut sorted_extra_dirs: Vec<PathBuf> = Vec::new();
    for extra in extra_dirs {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if p.is_dir() && added_dirs.insert(p.clone()) {
            sorted_extra_dirs.push(p);
        }
    }
    sorted_extra_dirs.sort();

    let pool_key = AcpPoolKey {
        bin_path: bin,
        cwd,
        perm_mode,
        skip_permissions,
        agent: settings.antigravity_agent.trim().to_string(),
        minimal_customizations: settings.antigravity_minimal_customizations,
        sorted_extra_dirs,
    };

    let desired_model = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(settings.antigravity_model.trim());

    let (worker, reused_worker) =
        match lease_acp_worker(&pool_key, session_request.map(|r| &r.key)).await {
            Some(w) => (w, true),
            None => (spawn_acp_worker(&pool_key).await?, false),
        };

    let first_outcome = run_acp_turn(
        worker,
        &pool_key,
        system_prompt,
        full_prompt,
        desired_model,
        execution_mode_off,
        session_request,
        true,
        tx,
    )
    .await;

    let final_outcome = match first_outcome {
        AcpTurnOutcome::Failed {
            err,
            emitted_any_chunk: false,
            reused_session,
            retryable: true,
        } if reused_worker || reused_session => {
            let fresh = spawn_acp_worker(&pool_key).await.map_err(|spawn_err| {
                format!("{err}; retry spawn failed: {spawn_err}")
            })?;
            run_acp_turn(
                fresh,
                &pool_key,
                system_prompt,
                full_prompt,
                desired_model,
                execution_mode_off,
                session_request,
                false,
                tx,
            )
            .await
        }
        other => other,
    };

    match final_outcome {
        AcpTurnOutcome::Completed {
            mut worker,
            session_id,
            prompt_chars,
            response_chars,
        } => {
            if let Some(req) = session_request {
                if let Some(last_turn) = req.history_turns.last() {
                    let fp = fingerprint_history_turns(&req.history_turns);
                    worker
                        .record_session(
                            req.key.clone(),
                            session_id,
                            last_turn.id.clone(),
                            fp,
                            prompt_chars,
                            response_chars,
                        )
                        .await;
                }
            }
            release_acp_worker(pool_key, *worker).await;
            Ok(())
        }
        AcpTurnOutcome::ClientCancelled => Ok(()),
        AcpTurnOutcome::Failed { err, .. } => Err(err),
    }
}

/// Spawns a background task to pre-warm 1 idle `agy acp` worker for the default pool key.
/// No-op if `CLANKERS_DISABLE_PREWARM=1` or if `agy` cannot be resolved.
pub fn spawn_acp_prewarm(settings: AppSettings) {
    if std::env::var("CLANKERS_DISABLE_PREWARM").ok().as_deref() == Some("1") {
        return;
    }
    let Some(bin) = resolve_antigravity_cli(&settings) else {
        return;
    };

    let cwd = resolve_acp_working_dir(None, &settings);
    let perm_mode =
        crate::models::normalize_antigravity_permission_mode(&settings.antigravity_permission_mode);
    let execution_mode_off = settings.execution_mode == "Off";
    let skip_permissions = perm_mode == "bypass" && !execution_mode_off;

    let pool_key = AcpPoolKey {
        bin_path: bin,
        cwd,
        perm_mode,
        skip_permissions,
        agent: settings.antigravity_agent.trim().to_string(),
        minimal_customizations: settings.antigravity_minimal_customizations,
        sorted_extra_dirs: Vec::new(),
    };

    tokio::spawn(async move {
        let already_warm = {
            let mut pool = acp_pool().lock().await;
            let _evicted = pool.prune_expired_and_dead();
            pool.idle.iter().any(|entry| entry.key == pool_key)
        };
        if already_warm {
            return;
        }
        if let Ok(worker) = spawn_acp_worker(&pool_key).await {
            release_acp_worker(pool_key, worker).await;
        }
    });
}

// ============================================================================
// Live Model Discovery (Antigravity ACP + Anthropic API + Claude Code CLI)
// ============================================================================

const MODELS_CACHE_TTL: Duration = Duration::from_secs(300);

fn models_cache() -> &'static RwLock<Option<(Instant, IntegrationsModelsResponse)>> {
    static CACHE: OnceLock<RwLock<Option<(Instant, IntegrationsModelsResponse)>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

fn parse_acp_models_from_session_result(
    session_resp: &Value,
) -> (Option<String>, Vec<ProviderModelOption>) {
    let models_obj = session_resp.get("result").and_then(|r| r.get("models"));
    let current_model_id = models_obj
        .and_then(|m| m.get("currentModelId"))
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = models_obj
        .and_then(|m| m.get("availableModels"))
        .and_then(|a| a.as_array())
    {
        for item in arr {
            let id = match item.get("modelId").and_then(|v| v.as_str()) {
                Some(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => continue,
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            if id.to_ascii_lowercase().contains("orchestrator")
                || name.to_ascii_lowercase().contains("orchestrator")
            {
                continue;
            }
            let is_default = current_model_id
                .as_deref()
                .map(|cur| cur.eq_ignore_ascii_case(&id))
                .unwrap_or(false);
            out.push(ProviderModelOption {
                id,
                name,
                provider: "antigravity".to_string(),
                is_default,
            });
        }
    }
    (current_model_id, out)
}

fn parse_acp_modes_from_session_result(session_resp: &Value) -> Vec<ProviderPermissionModeOption> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if let Some(arr) = session_resp
        .pointer("/result/modes/availableModes")
        .and_then(|a| a.as_array())
    {
        for item in arr {
            let id = match item.get("id").and_then(|v| v.as_str()) {
                Some(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => continue,
            };
            let key = id.to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            let description = item
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            out.push(ProviderPermissionModeOption {
                id,
                name,
                description,
            });
        }
    }

    if out.is_empty() {
        return default_antigravity_permission_modes();
    }

    if !out
        .iter()
        .any(|m| m.id.eq_ignore_ascii_case("bypass") || m.id.eq_ignore_ascii_case("turbo"))
    {
        out.push(ProviderPermissionModeOption {
            id: "bypass".to_string(),
            name: "Turbo".to_string(),
            description: "Auto-approve all edits and commands without asking.".to_string(),
        });
    }

    out
}

fn unavailable_antigravity_models_group(error: String) -> ProviderModelsGroup {
    ProviderModelsGroup {
        provider: "antigravity".to_string(),
        available: false,
        source: "unavailable".to_string(),
        current_model_id: None,
        models: vec![],
        permission_modes: default_antigravity_permission_modes(),
        error: Some(error),
    }
}

pub async fn list_antigravity_acp_models(settings: &AppSettings) -> ProviderModelsGroup {
    let bin = match resolve_antigravity_cli(settings) {
        Some(b) => b,
        None => {
            return unavailable_antigravity_models_group(
                "Antigravity CLI (`agy`) not found in PATH. Install `agy` to pull live ACP models."
                    .to_string(),
            );
        }
    };

    let cwd_str = env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_string());

    let mut child = match Command::new(&bin)
        .arg("acp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return unavailable_antigravity_models_group(format!(
                "Failed to launch `agy acp`: {e}"
            ));
        }
    };

    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            return unavailable_antigravity_models_group(
                "Failed to open `agy acp` stdin".to_string(),
            );
        }
    };
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            return unavailable_antigravity_models_group(
                "Failed to open `agy acp` stdout".to_string(),
            );
        }
    };

    let mut lines = BufReader::new(stdout).lines();

    let init_ok = send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": { "name": "clankers", "version": "1.0.0" }
            }
        }),
    )
    .await;

    if let Err(e) = init_ok {
        let _ = child.kill().await;
        return unavailable_antigravity_models_group(format!("ACP initialize write failed: {e}"));
    }

    match read_acp_response(&mut lines, 1, Duration::from_secs(10)).await {
        Ok(resp) if resp.get("error").is_none() => {}
        Ok(resp) => {
            let msg = resp
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("ACP initialize failed");
            let _ = child.kill().await;
            return unavailable_antigravity_models_group(format!("ACP initialize failed: {msg}"));
        }
        Err(e) => {
            let _ = child.kill().await;
            return unavailable_antigravity_models_group(e);
        }
    }

    if let Err(e) = send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {
                "cwd": cwd_str,
                "mcpServers": []
            }
        }),
    )
    .await
    {
        let _ = child.kill().await;
        return unavailable_antigravity_models_group(format!("ACP session/new write failed: {e}"));
    }

    let session_resp = read_acp_response(&mut lines, 2, Duration::from_secs(15)).await;
    let _ = child.kill().await;
    let _ = child.wait().await;

    match session_resp {
        Ok(resp) => {
            if let Some(err) = resp.get("error") {
                let msg = err
                    .get("message")
                    .and_then(|m| m.as_str())
                    .unwrap_or("ACP session/new failed");
                return unavailable_antigravity_models_group(format!(
                    "ACP session/new failed: {msg}. Ensure you are signed in via `agy acp --login`."
                ));
            }
            let (current_model_id, models) = parse_acp_models_from_session_result(&resp);
            let permission_modes = parse_acp_modes_from_session_result(&resp);
            ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: true,
                source: "acp".to_string(),
                current_model_id,
                models,
                permission_modes,
                error: None,
            }
        }
        Err(e) => unavailable_antigravity_models_group(e),
    }
}

fn resolve_claude_acp_command() -> Option<(PathBuf, Vec<String>)> {
    let find_bin = |name: &str| -> Option<PathBuf> {
        if let Some(p) = find_in_path(name) {
            return Some(p);
        }
        let mut fallbacks = vec![
            PathBuf::from("/opt/homebrew/bin").join(name),
            PathBuf::from("/usr/local/bin").join(name),
        ];
        if let Some(home) = dirs::home_dir() {
            fallbacks.push(home.join(".local/bin").join(name));
            fallbacks.push(home.join(".bun/bin").join(name));
        }
        fallbacks.into_iter().find(|p| p.is_file())
    };

    if let Some(npx) = find_bin("npx") {
        return Some((
            npx,
            vec![
                "-y".to_string(),
                "@agentclientprotocol/claude-agent-acp".to_string(),
            ],
        ));
    }
    if let Some(bunx) = find_bin("bunx") {
        return Some((
            bunx,
            vec!["@agentclientprotocol/claude-agent-acp".to_string()],
        ));
    }
    None
}

pub fn parse_claude_acp_models_from_session_result(
    session_resp: &Value,
    settings: &AppSettings,
) -> Option<(
    Option<String>,
    Vec<ProviderModelOption>,
    Vec<ProviderPermissionModeOption>,
)> {
    let config_options = session_resp
        .pointer("/result/configOptions")
        .and_then(Value::as_array)?;
    let model_opt = config_options
        .iter()
        .find(|o| o.get("id").and_then(Value::as_str) == Some("model"))?;
    let raw_options = model_opt.get("options").and_then(Value::as_array)?;

    let session_effort_levels: Vec<String> = config_options
        .iter()
        .find(|o| o.get("id").and_then(Value::as_str) == Some("effort"))
        .and_then(|o| o.get("options"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.get("value").and_then(Value::as_str))
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty() && s != "default")
                .collect()
        })
        .unwrap_or_default();

    let session_current_model = model_opt
        .get("currentValue")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "default");

    let configured = settings.claude_model.trim();
    let (configured_base, configured_effort) = if configured.is_empty() {
        (String::new(), None)
    } else {
        split_claude_model_and_effort(configured)
    };
    let target_default_base = if !configured_base.is_empty() {
        configured_base.to_ascii_lowercase()
    } else {
        session_current_model.unwrap_or_else(|| "opus".to_string())
    };
    let target_default_effort = configured_effort
        .as_deref()
        .map(|s| s.to_ascii_lowercase());

    let mut by_alias: HashMap<String, &Value> = HashMap::new();
    for item in raw_options {
        if let Some(val) = item.get("value").and_then(Value::as_str) {
            let key = val.trim().to_ascii_lowercase();
            if !key.is_empty() && key != "default" {
                by_alias.entry(key).or_insert(item);
            }
        }
    }

    let mut models = Vec::new();
    for (alias, fallback_name) in CLAUDE_MODEL_ALIASES {
        let Some(item) = by_alias.get(alias).copied() else {
            continue;
        };
        let raw_name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(fallback_name);
        let display_name = normalize_claude_display_name(raw_name, alias);

        let mut efforts: Vec<String> = item
            .pointer("/_meta/jetbrains/air/reasoningEfforts/values")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s != "default")
                    .collect()
            })
            .unwrap_or_default();

        if efforts.is_empty() {
            efforts = if !session_effort_levels.is_empty() {
                session_effort_levels.clone()
            } else {
                CLAUDE_DEFAULT_EFFORT_LEVELS
                    .iter()
                    .map(|s| s.to_string())
                    .collect()
            };
        }

        let recommended = item
            .pointer("/_meta/jetbrains/air/reasoningEfforts/recommended")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "medium".to_string());
        let preferred_effort = target_default_effort
            .as_deref()
            .unwrap_or(recommended.as_str());

        for eff in &efforts {
            let id = format!("{alias}-{eff}");
            let is_default = target_default_base.eq_ignore_ascii_case(alias)
                && preferred_effort.eq_ignore_ascii_case(eff);
            models.push(ProviderModelOption {
                id,
                name: format!("{display_name} ({})", format_effort_display_name(eff)),
                provider: "claude_code".to_string(),
                is_default,
            });
        }
    }

    if models.is_empty() {
        return None;
    }

    if !models.iter().any(|m| m.is_default) {
        let idx = models
            .iter()
            .position(|m| m.id.starts_with(&format!("{target_default_base}-")))
            .unwrap_or(0);
        if let Some(slot) = models.get_mut(idx) {
            slot.is_default = true;
        }
    }

    let current_model_id = models
        .iter()
        .find(|m| m.is_default)
        .map(|m| m.id.clone());

    let mut permission_modes = Vec::new();
    if let Some(arr) = session_resp
        .pointer("/result/modes/availableModes")
        .and_then(Value::as_array)
    {
        let mut seen = HashSet::new();
        for item in arr {
            let Some(id) = item
                .get("id")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if !seen.insert(id.to_ascii_lowercase()) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            permission_modes.push(ProviderPermissionModeOption {
                id,
                name,
                description,
            });
        }
    }
    if permission_modes.is_empty() {
        permission_modes = default_claude_permission_modes();
    }

    Some((current_model_id, models, permission_modes))
}

pub async fn list_claude_acp_models(settings: &AppSettings) -> ProviderModelsGroup {
    if resolve_claude_cli(settings).is_none() {
        return list_claude_code_models(settings);
    }
    let Some((bin, args)) = resolve_claude_acp_command() else {
        return list_claude_code_models(settings);
    };

    let cwd_str = env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_string());

    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for var in CLAUDE_API_BILLING_ENV_VARS {
        cmd.env_remove(var);
    }

    let Ok(mut child) = cmd.spawn() else {
        return list_claude_code_models(settings);
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill().await;
        return list_claude_code_models(settings);
    };

    let mut lines = BufReader::new(stdout).lines();

    let init_ok = send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false,
                    "_meta": {
                        "jetbrains": {
                            "air": {
                                "reasoningEfforts": true,
                                "recommendedConfigValue": true
                            }
                        }
                    }
                },
                "clientInfo": { "name": "clankers", "version": "1.0.0" }
            }
        }),
    )
    .await;

    if init_ok.is_err()
        || !matches!(
            read_acp_response(&mut lines, 1, Duration::from_secs(10)).await,
            Ok(resp) if resp.get("error").is_none()
        )
    {
        let _ = child.kill().await;
        return list_claude_code_models(settings);
    }

    if send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {
                "cwd": cwd_str,
                "mcpServers": []
            }
        }),
    )
    .await
    .is_err()
    {
        let _ = child.kill().await;
        return list_claude_code_models(settings);
    }

    let session_resp = read_acp_response(&mut lines, 2, Duration::from_secs(12)).await;
    let _ = child.kill().await;
    let _ = child.wait().await;

    if let Ok(resp) = session_resp {
        if resp.get("error").is_none() {
            if let Some((current_model_id, models, permission_modes)) =
                parse_claude_acp_models_from_session_result(&resp, settings)
            {
                return ProviderModelsGroup {
                    provider: "claude_code".to_string(),
                    available: true,
                    source: "acp".to_string(),
                    current_model_id,
                    models,
                    permission_modes,
                    error: None,
                };
            }
        }
    }

    list_claude_code_models(settings)
}

pub async fn fetch_all_integration_models(
    settings: &AppSettings,
    force_refresh: bool,
) -> IntegrationsModelsResponse {
    if !force_refresh {
        let guard = models_cache().read().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed() < MODELS_CACHE_TTL {
                return cached.clone();
            }
        }
    }

    let (antigravity, claude_code) = tokio::join!(
        list_antigravity_acp_models(settings),
        list_claude_acp_models(settings)
    );

    let res = IntegrationsModelsResponse {
        antigravity,
        claude_code,
        fetched_at: Utc::now().to_rfc3339(),
    };

    let mut guard = models_cache().write().await;
    *guard = Some((Instant::now(), res.clone()));
    res
}

pub async fn check_all_integrations(settings: &AppSettings) -> IntegrationsStatusResponse {
    let (antigravity, claude_code) =
        tokio::join!(check_antigravity(settings), check_claude_code(settings));
    IntegrationsStatusResponse {
        antigravity,
        claude_code,
    }
}

pub async fn test_integration(
    settings: &AppSettings,
    integration: &str,
) -> Result<IntegrationCheck, String> {
    match integration.trim() {
        "antigravity" | "agy" | "acp" => Ok(check_antigravity(settings).await),
        "claude_code" | "claude" => Ok(check_claude_code(settings).await),
        other => Err(format!("Unknown integration: {other}")),
    }
}

const USAGE_CACHE_TTL: Duration = Duration::from_secs(60);

fn usage_cache() -> &'static RwLock<Option<(Instant, AntigravityUsageResponse)>> {
    static CACHE: OnceLock<RwLock<Option<(Instant, AntigravityUsageResponse)>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

pub fn parse_antigravity_usage_json(raw: &str) -> Result<AntigravityUsageResponse, String> {
    let parsed: Value =
        serde_json::from_str(raw.trim()).map_err(|e| format!("Invalid usage JSON: {e}"))?;

    if let Some(status) = parsed.get("status").and_then(|v| v.as_str()) {
        if !status.eq_ignore_ascii_case("SUCCESS") {
            let msg = parsed
                .get("response")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("Antigravity usage returned status {status}"));
            return Err(msg);
        }
    }

    let data = parsed
        .get("command")
        .and_then(|c| c.get("data"))
        .ok_or_else(|| "Missing command.data in Antigravity usage output".to_string())?;

    let description = data
        .get("description")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut groups = Vec::new();
    if let Some(raw_groups) = data.get("groups").and_then(|v| v.as_array()) {
        for g in raw_groups {
            let g_name = g
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Models".to_string());
            let g_desc = g
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());

            let mut buckets = Vec::new();
            if let Some(raw_buckets) = g.get("buckets").and_then(|v| v.as_array()) {
                for b in raw_buckets {
                    let id = b
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    let name = b
                        .get("name")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .unwrap_or_else(|| id.clone());
                    let window = b
                        .get("window")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .unwrap_or_default();
                    let remaining_fraction = b
                        .get("remaining_fraction")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0);
                    let remaining_pct = (remaining_fraction * 100.0).clamp(0.0, 100.0);
                    let used_pct = ((1.0 - remaining_fraction) * 100.0).clamp(0.0, 100.0);
                    let reset_time = b
                        .get("reset_time")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty() && !s.starts_with("1970-01-01"));
                    let b_desc = b
                        .get("description")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());

                    buckets.push(AntigravityQuotaBucket {
                        id,
                        name,
                        window,
                        remaining_fraction,
                        remaining_pct,
                        used_pct,
                        reset_time,
                        description: b_desc,
                    });
                }
            }

            groups.push(AntigravityQuotaGroup {
                name: g_name,
                description: g_desc,
                buckets,
            });
        }
    }

    Ok(AntigravityUsageResponse {
        available: true,
        description,
        groups,
        fetched_at: Utc::now().to_rfc3339(),
        error: None,
    })
}

pub async fn fetch_antigravity_usage(
    settings: &AppSettings,
    force_refresh: bool,
) -> AntigravityUsageResponse {
    if !force_refresh {
        let guard = usage_cache().read().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed() < USAGE_CACHE_TTL {
                return cached.clone();
            }
        }
    }

    let make_err = |msg: String| AntigravityUsageResponse {
        available: false,
        description: None,
        groups: vec![],
        fetched_at: Utc::now().to_rfc3339(),
        error: Some(msg),
    };

    let Some(bin) = resolve_antigravity_cli(settings) else {
        return make_err(
            "Antigravity CLI (`agy`) not found. Install it and run `agy acp --login`."
                .to_string(),
        );
    };

    let mut cmd = Command::new(&bin);
    cmd.args(["usage", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let out = match tokio::time::timeout(Duration::from_secs(10), cmd.output()).await {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return make_err(format!("Failed to run `agy usage --json`: {e}")),
        Err(_) => return make_err("Timed out after 10s fetching Antigravity usage".to_string()),
    };

    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();

    if !out.status.success() {
        let detail = if !stderr.is_empty() {
            stderr
        } else {
            stdout.trim().to_string()
        };
        return make_err(if detail.is_empty() {
            format!("`agy usage --json` exited with status {}", out.status)
        } else {
            detail
        });
    }

    match parse_antigravity_usage_json(&stdout) {
        Ok(res) => {
            let mut guard = usage_cache().write().await;
            *guard = Some((Instant::now(), res.clone()));
            res
        }
        Err(e) => make_err(e),
    }
}

// ============================================================================
// Claude Code ACP Quota / Usage
// ============================================================================

fn claude_usage_cache() -> &'static RwLock<Option<(Instant, AntigravityUsageResponse)>> {
    static CACHE: OnceLock<RwLock<Option<(Instant, AntigravityUsageResponse)>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

fn is_reset_time_expired(reset_time: Option<&str>) -> bool {
    let Some(raw) = reset_time.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc) <= Utc::now())
        .unwrap_or(false)
}

pub fn prune_expired_usage(usage: &AntigravityUsageResponse) -> Option<AntigravityUsageResponse> {
    if !usage.available {
        return None;
    }
    let mut groups = Vec::new();
    for g in &usage.groups {
        let buckets: Vec<AntigravityQuotaBucket> = g
            .buckets
            .iter()
            .filter(|b| !is_reset_time_expired(b.reset_time.as_deref()))
            .cloned()
            .collect();
        if !buckets.is_empty() {
            groups.push(AntigravityQuotaGroup {
                name: g.name.clone(),
                description: g.description.clone(),
                buckets,
            });
        }
    }
    if groups.is_empty() {
        return None;
    }
    Some(AntigravityUsageResponse {
        available: true,
        description: usage.description.clone(),
        groups,
        fetched_at: usage.fetched_at.clone(),
        error: None,
    })
}

pub async fn record_claude_usage(usage: AntigravityUsageResponse) {
    if !usage.available || usage.groups.is_empty() {
        return;
    }
    let mut guard = claude_usage_cache().write().await;
    *guard = Some((Instant::now(), usage));
}

pub async fn get_cached_claude_usage(max_age: Option<Duration>) -> Option<AntigravityUsageResponse> {
    let guard = claude_usage_cache().read().await;
    let (ts, cached) = guard.as_ref()?;
    if let Some(ttl) = max_age {
        if ts.elapsed() >= ttl {
            return None;
        }
    }
    prune_expired_usage(cached)
}

fn make_claude_quota_bucket(
    id: String,
    name: String,
    window: String,
    used_pct: f64,
    reset_time: Option<String>,
) -> AntigravityQuotaBucket {
    let used = used_pct.clamp(0.0, 100.0);
    let remaining_pct = (100.0 - used).clamp(0.0, 100.0);
    let remaining_fraction = (remaining_pct / 100.0).clamp(0.0, 1.0);
    AntigravityQuotaBucket {
        id,
        name,
        window,
        remaining_fraction,
        remaining_pct,
        used_pct: used,
        reset_time,
        description: None,
    }
}

pub fn parse_claude_acp_quota_pools(value: &Value) -> Option<AntigravityUsageResponse> {
    let pools = value
        .get("pools")
        .or_else(|| value.pointer("/result/pools"))
        .or_else(|| value.pointer("/params/pools"))
        .and_then(Value::as_array)?;

    let mut buckets = Vec::new();
    let mut seen_ids = HashSet::new();

    for pool in pools {
        let pool_id = pool
            .get("poolId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let pool_label = pool
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let Some(meters) = pool.get("meters").and_then(Value::as_array) else {
            continue;
        };

        for meter in meters {
            let Some(used_pct) = meter.get("usedPercent").and_then(Value::as_f64) else {
                continue;
            };
            if !used_pct.is_finite() {
                continue;
            }
            let reset_time = meter
                .get("resetsAt")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !s.starts_with("1970-01-01"));
            if is_reset_time_expired(reset_time.as_deref()) {
                continue;
            }

            let meter_id = meter
                .get("meterId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let meter_label = meter
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let raw_window = meter
                .get("window")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();

            if pool_id == "plan" {
                let (id, name, window) =
                    if meter_id == "seven_day" || raw_window.eq_ignore_ascii_case("P7D") {
                        (
                            "claude-weekly".to_string(),
                            "Weekly limit".to_string(),
                            "weekly".to_string(),
                        )
                    } else if meter_id == "five_hour" || raw_window.eq_ignore_ascii_case("PT5H") {
                        (
                            "claude-5h".to_string(),
                            "5-hour limit".to_string(),
                            "5h".to_string(),
                        )
                    } else {
                        let fallback_name = if !meter_label.is_empty() {
                            meter_label.to_string()
                        } else {
                            meter_id.to_string()
                        };
                        (
                            format!("claude-{meter_id}"),
                            fallback_name,
                            raw_window.to_string(),
                        )
                    };
                if seen_ids.insert(id.clone()) {
                    buckets.push(make_claude_quota_bucket(
                        id,
                        name,
                        window,
                        used_pct,
                        reset_time,
                    ));
                }
            } else if pool_id.starts_with("seven_day_") {
                let id = format!("claude-model-{pool_id}");
                let name = if !pool_label.is_empty() {
                    pool_label.to_string()
                } else {
                    pool_id.to_string()
                };
                if seen_ids.insert(id.clone()) {
                    buckets.push(make_claude_quota_bucket(
                        id,
                        name,
                        "model_weekly".to_string(),
                        used_pct,
                        reset_time,
                    ));
                }
            } else if pool_id == "extra_usage" {
                let id = "claude-extra-usage".to_string();
                let name = if !meter_label.is_empty() {
                    meter_label.to_string()
                } else {
                    "Extra usage".to_string()
                };
                if seen_ids.insert(id.clone()) {
                    buckets.push(make_claude_quota_bucket(
                        id,
                        name,
                        "monthly".to_string(),
                        used_pct,
                        reset_time,
                    ));
                }
            }
        }
    }

    if buckets.is_empty() {
        return None;
    }

    Some(AntigravityUsageResponse {
        available: true,
        description: Some("Claude Code subscription limits".to_string()),
        groups: vec![AntigravityQuotaGroup {
            name: "Claude".to_string(),
            description: Some("Claude Code subscription".to_string()),
            buckets,
        }],
        fetched_at: Utc::now().to_rfc3339(),
        error: None,
    })
}

fn unix_secs_to_rfc3339(secs: i64) -> Option<String> {
    if secs <= 0 {
        return None;
    }
    chrono::DateTime::<Utc>::from_timestamp(secs, 0).map(|dt| dt.to_rfc3339())
}

pub fn parse_claude_rate_limit_info(info: &Value) -> Option<AntigravityUsageResponse> {
    let mut buckets = Vec::new();
    let mut seen_ids = HashSet::new();

    let mut push_window = |win_type: &str, util: f64, resets_at: Option<i64>| {
        if !util.is_finite() {
            return;
        }
        // rate_limit_event utilization is a 0..1 fraction (e.g. 0.12 = 12%); guard against 0..100 values
        let used_pct = if util <= 1.0 { util * 100.0 } else { util };
        let reset_time = resets_at.and_then(unix_secs_to_rfc3339);
        if is_reset_time_expired(reset_time.as_deref()) {
            return;
        }
        let (id, name, window) = match win_type {
            "seven_day" | "seven_day_overage_included" => (
                "claude-weekly".to_string(),
                "Weekly limit".to_string(),
                "weekly".to_string(),
            ),
            "five_hour" => (
                "claude-5h".to_string(),
                "5-hour limit".to_string(),
                "5h".to_string(),
            ),
            "seven_day_opus" => (
                "claude-model-seven_day_opus".to_string(),
                "Opus weekly".to_string(),
                "model_weekly".to_string(),
            ),
            "seven_day_sonnet" => (
                "claude-model-seven_day_sonnet".to_string(),
                "Sonnet weekly".to_string(),
                "model_weekly".to_string(),
            ),
            "seven_day_fable" => (
                "claude-model-seven_day_fable".to_string(),
                "Fable weekly".to_string(),
                "model_weekly".to_string(),
            ),
            _ => return,
        };
        if seen_ids.insert(id.clone()) {
            buckets.push(make_claude_quota_bucket(
                id,
                name,
                window,
                used_pct,
                reset_time,
            ));
        }
    };

    if let Some(unified) = info.get("unifiedWindows").and_then(Value::as_object) {
        for key in [
            "seven_day",
            "seven_day_overage_included",
            "five_hour",
            "seven_day_opus",
            "seven_day_sonnet",
            "seven_day_fable",
        ] {
            if let Some(entry) = unified.get(key) {
                if let Some(util) = entry.get("utilization").and_then(Value::as_f64) {
                    let resets = entry.get("resetsAt").and_then(Value::as_i64);
                    push_window(key, util, resets);
                }
            }
        }
    }

    if let (Some(kind), Some(util)) = (
        info.get("rateLimitType").and_then(Value::as_str),
        info.get("utilization").and_then(Value::as_f64),
    ) {
        let resets = info.get("resetsAt").and_then(Value::as_i64);
        push_window(kind, util, resets);
    }

    if buckets.is_empty() {
        return None;
    }

    Some(AntigravityUsageResponse {
        available: true,
        description: Some("Claude Code subscription limits".to_string()),
        groups: vec![AntigravityQuotaGroup {
            name: "Claude".to_string(),
            description: Some("Claude Code subscription".to_string()),
            buckets,
        }],
        fetched_at: Utc::now().to_rfc3339(),
        error: None,
    })
}

pub async fn probe_claude_acp_usage(settings: &AppSettings) -> Result<Option<AntigravityUsageResponse>, String> {
    if resolve_claude_cli(settings).is_none() {
        return Err("Claude Code CLI (`claude`) not found. Install it and run `claude auth login`.".to_string());
    }
    let Some((bin, args)) = resolve_claude_acp_command() else {
        return Err("Claude ACP runner (`npx` or `bunx`) not found in PATH.".to_string());
    };

    let cwd_str = env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_string());

    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for var in CLAUDE_API_BILLING_ENV_VARS {
        cmd.env_remove(var);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn Claude ACP: {e}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Claude ACP stdin unavailable".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Claude ACP stdout unavailable".to_string())?;
    let mut lines = BufReader::new(stdout).lines();

    send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": 1,
                "clientCapabilities": {
                    "fs": { "readTextFile": false, "writeTextFile": false },
                    "terminal": false
                },
                "clientInfo": { "name": "clankers", "version": "1.0.0" }
            }
        }),
    )
    .await?;

    let init_resp = read_acp_response(&mut lines, 1, Duration::from_secs(10)).await?;
    if let Some(err) = init_resp.get("error") {
        let _ = child.kill().await;
        return Err(format!("Claude ACP initialize failed: {err}"));
    }

    send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {
                "cwd": cwd_str,
                "mcpServers": []
            }
        }),
    )
    .await?;

    let session_resp = read_acp_response(&mut lines, 2, Duration::from_secs(10)).await?;
    if let Some(err) = session_resp.get("error") {
        let _ = child.kill().await;
        return Err(format!("Claude ACP session/new failed: {err}"));
    }

    send_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "quota/status",
            "params": {}
        }),
    )
    .await?;

    let quota_resp = read_acp_response(&mut lines, 3, Duration::from_secs(8)).await;
    let _ = child.kill().await;
    let _ = child.wait().await;

    let resp = quota_resp?;
    if let Some(err) = resp.get("error") {
        return Err(format!("Claude ACP quota/status failed: {err}"));
    }
    Ok(parse_claude_acp_quota_pools(&resp))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_claude_code_args_maps_settings() {
        let mut settings = AppSettings::default();
        let args = build_claude_code_args("", None, &[], &settings);
        assert_eq!(
            args,
            vec![
                "-p",
                "--no-session-persistence",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--autocompact",
                "160000",
                "--exclude-dynamic-system-prompt-sections",
            ]
        );
        assert!(!args.iter().any(|a| a == "--bare"));
        assert!(!args.iter().any(|a| a == "--effort"));

        settings.claude_permission_mode = "acceptEdits".into();
        let args = build_claude_code_args("Be terse", Some("opus"), &["/tmp/a".into()], &settings);
        let joined = args.join(" ");
        assert!(args.iter().any(|a| a == "--no-session-persistence"));
        assert!(args.iter().any(|a| a == "--exclude-dynamic-system-prompt-sections"));
        assert!(joined.contains("--autocompact 160000"));
        assert!(!args.iter().any(|a| a == "--bare"));
        assert!(!args.iter().any(|a| a == "--effort"));
        assert!(joined.contains("--append-system-prompt Be terse"));
        assert!(joined.contains("--model opus"));
        assert!(joined.contains("--permission-mode acceptEdits"));
        assert!(joined.contains("--add-dir /tmp/a"));

        settings.claude_permission_mode = "bypassPermissions".into();
        settings.execution_mode = "Off".into();
        let args = build_claude_code_args("", None, &[], &settings);
        assert!(args.iter().any(|a| a == "--no-session-persistence"));
        assert!(args.iter().any(|a| a == "--exclude-dynamic-system-prompt-sections"));
        assert!(args.windows(2).any(|w| w == ["--autocompact", "160000"]));
        assert!(!args.iter().any(|a| a == "--bare"));
        assert!(!args.iter().any(|a| a == "--permission-mode"));
    }

    #[test]
    fn test_is_frontier_claude_model() {
        assert!(is_frontier_claude_model(Some("opus")));
        assert!(is_frontier_claude_model(Some("claude-opus-4-6")));
        assert!(is_frontier_claude_model(Some("  OPUS  ")));
        assert!(is_frontier_claude_model(Some("fable")));
        assert!(is_frontier_claude_model(Some("  Fable ")));
        assert!(!is_frontier_claude_model(Some("sonnet")));
        assert!(!is_frontier_claude_model(Some("claude-sonnet-4-5")));
        assert!(!is_frontier_claude_model(Some("haiku")));
        assert!(!is_frontier_claude_model(Some("")));
        assert!(!is_frontier_claude_model(Some("   ")));
        assert!(!is_frontier_claude_model(None));
    }

    #[test]
    fn test_build_claude_code_args_minimal_mode_opus() {
        let settings = AppSettings {
            claude_minimal_mode: true,
            ..Default::default()
        };

        let args = build_claude_code_args("Be concise", Some("opus"), &[], &settings);
        assert!(args.iter().any(|a| a == "--no-session-persistence"));
        assert!(args.iter().any(|a| a == "--system-prompt"));
        assert!(!args.iter().any(|a| a == "--append-system-prompt"));
        assert!(!args.iter().any(|a| a == "--exclude-dynamic-system-prompt-sections"));
        assert!(!args.iter().any(|a| a == "--bare"));
        assert!(args.windows(2).any(|w| w == ["--tools", "Bash"]));
        assert!(args.iter().any(|a| a == "--safe-mode"));
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert!(args.windows(2).any(|w| w == ["--effort", "high"]));

        let prompt_idx = args.iter().position(|a| a == "--system-prompt").unwrap();
        let prompt_val = &args[prompt_idx + 1];
        assert!(prompt_val.contains("Bash"));
        assert!(prompt_val.contains("Be concise"));
    }

    #[test]
    fn test_build_claude_code_args_minimal_mode_non_frontier_falls_back() {
        let settings = AppSettings {
            claude_minimal_mode: true,
            ..Default::default()
        };

        for model in [Some("sonnet"), Some("haiku"), None] {
            let args = build_claude_code_args("Be terse", model, &[], &settings);
            assert!(args.iter().any(|a| a == "--no-session-persistence"));
            assert!(args.iter().any(|a| a == "--exclude-dynamic-system-prompt-sections"));
            assert!(args.windows(2).any(|w| w == ["--append-system-prompt", "Be terse"]));
            assert!(!args.iter().any(|a| a == "--system-prompt"));
            assert!(!args.iter().any(|a| a == "--tools"));
            assert!(!args.iter().any(|a| a == "--safe-mode"));
            assert!(!args.iter().any(|a| a == "--strict-mcp-config"));
            assert!(!args.iter().any(|a| a == "--effort"));
            assert!(!args.iter().any(|a| a == "--bare"));
        }
    }

    #[test]
    fn test_build_claude_code_args_minimal_mode_disabled_preserves_opus() {
        let settings = AppSettings {
            claude_minimal_mode: false,
            ..Default::default()
        };

        let args = build_claude_code_args("Be terse", Some("opus"), &[], &settings);
        assert!(args.iter().any(|a| a == "--no-session-persistence"));
        assert!(args.iter().any(|a| a == "--exclude-dynamic-system-prompt-sections"));
        assert!(args.windows(2).any(|w| w == ["--append-system-prompt", "Be terse"]));
        assert!(!args.iter().any(|a| a == "--system-prompt"));
        assert!(!args.iter().any(|a| a == "--tools"));
        assert!(!args.iter().any(|a| a == "--safe-mode"));
        assert!(!args.iter().any(|a| a == "--strict-mcp-config"));
        assert!(!args.iter().any(|a| a == "--effort"));
        assert!(!args.iter().any(|a| a == "--bare"));
    }

    #[test]
    fn test_extract_claude_result_input_tokens() {
        let full = json!({
            "type": "result",
            "usage": {
                "input_tokens": 120,
                "cache_read_input_tokens": 4500,
                "cache_creation_input_tokens": 380,
                "output_tokens": 99
            }
        });
        assert_eq!(extract_claude_result_input_tokens(&full), Some(5000));

        let partial = json!({
            "type": "result",
            "usage": {
                "cache_read_input_tokens": 250
            }
        });
        assert_eq!(extract_claude_result_input_tokens(&partial), Some(250));

        let zero = json!({
            "type": "result",
            "usage": {
                "input_tokens": 0,
                "cache_read_input_tokens": 0,
                "cache_creation_input_tokens": 0
            }
        });
        assert_eq!(extract_claude_result_input_tokens(&zero), None);

        let no_usage = json!({ "type": "result", "result": "ok" });
        assert_eq!(extract_claude_result_input_tokens(&no_usage), None);

        let non_result = json!({
            "type": "assistant",
            "usage": { "input_tokens": 500 }
        });
        assert_eq!(extract_claude_result_input_tokens(&non_result), None);
    }

    #[test]
    fn test_claude_stream_line_text_dedupes_partials_and_surfaces_errors() {
        let mut partials = false;
        let delta = json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}});
        assert_eq!(claude_stream_line_text(&delta, &mut partials, false).unwrap().as_deref(), Some("Hi"));
        assert!(partials);

        let thinking = json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hmm"}}});
        assert_eq!(claude_stream_line_text(&thinking, &mut partials, true).unwrap(), None);

        let full = json!({"type":"assistant","message":{"content":[{"type":"text","text":"Hi"}]}});
        assert_eq!(claude_stream_line_text(&full, &mut partials, true).unwrap(), None);

        let result = json!({"type":"result","is_error":false,"result":"Hi"});
        assert_eq!(claude_stream_line_text(&result, &mut partials, true).unwrap(), None);

        let mut fresh = false;
        assert_eq!(
            claude_stream_line_text(&full, &mut fresh, false).unwrap().as_deref(),
            Some("Hi")
        );
        assert_eq!(
            claude_stream_line_text(&result, &mut fresh, false).unwrap().as_deref(),
            Some("Hi")
        );

        let err = json!({"type":"result","is_error":true,"result":"Not logged in"});
        assert_eq!(claude_stream_line_text(&err, &mut fresh, true).unwrap_err(), "Not logged in");
    }

    #[tokio::test]
    async fn test_stream_claude_code_streams_and_strips_api_key_env() {
        use std::os::unix::fs::PermissionsExt;

        let script_path =
            std::env::temp_dir().join(format!("mock-claude-{}.py", uuid::Uuid::new_v4()));
        let script = r#"#!/usr/bin/env python3
import json, os, sys
prompt = sys.stdin.read()
billing = "api" if os.environ.get("ANTHROPIC_API_KEY") else "subscription"
for text in ["echo:", prompt, " via ", billing, " model=", sys.argv[sys.argv.index("--model") + 1]]:
    print(json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}}}), flush=True)
print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": "dup"}]}}), flush=True)
print(json.dumps({"type": "result", "is_error": False, "result": "dup"}), flush=True)
"#;
        std::fs::write(&script_path, script).unwrap();
        std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755)).unwrap();

        let settings = AppSettings {
            claude_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };

        std::env::set_var("ANTHROPIC_API_KEY", "sk-test-should-be-stripped");
        let (tx, mut rx) = mpsc::channel(32);
        let result =
            stream_claude_code("sys", "hello", Some("sonnet"), None, &[], &settings, &tx).await;
        std::env::remove_var("ANTHROPIC_API_KEY");
        drop(tx);
        let _ = std::fs::remove_file(&script_path);

        result.unwrap();
        let mut out = String::new();
        while let Some(chunk) = rx.recv().await {
            out.push_str(&chunk.unwrap());
        }
        assert_eq!(out, "echo:hello via subscription model=sonnet");
    }

    #[tokio::test]
    async fn test_stream_antigravity_acp_streams_chunks_sets_model_and_handles_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let script_path = std::env::temp_dir().join(format!(
            "mock-agy-stream-{}.py",
            uuid::Uuid::new_v4()
        ));
        let script = r#"#!/usr/bin/env python3
import json, sys

if len(sys.argv) < 2 or sys.argv[1] != "acp":
    sys.stderr.write("expected acp subcommand\n")
    sys.exit(2)

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

chosen_model = None
for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": 1}})
    elif method == "session/new":
        send({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "sessionId": "sess-dm-1",
                "models": {
                    "currentModelId": "flash",
                    "availableModels": [
                        {"modelId": "flash", "name": "Flash"},
                        {"modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)"}
                    ]
                }
            }
        })
    elif method == "session/set_model":
        chosen_model = msg.get("params", {}).get("modelId")
        send({"jsonrpc": "2.0", "id": req_id, "result": {"ok": True}})
    elif method == "session/prompt":
        send({
            "jsonrpc": "2.0",
            "id": 99,
            "method": "session/request_permission",
            "params": {
                "toolCall": {"title": "Read file"},
                "options": [{"optionId": "allow-1", "name": "Allow once", "kind": "allow_once"}]
            }
        })
        perm_reply = json.loads(sys.stdin.readline())
        outcome = perm_reply.get("result", {}).get("outcome", {}).get("outcome")
        send({
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {
                "sessionId": "sess-dm-1",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": f"Hello from ACP ({chosen_model}, {outcome})"}
                }
            }
        })
        send({"jsonrpc": "2.0", "id": req_id, "result": {"stopReason": "end_turn"}})
        break
"#;
        std::fs::write(&script_path, script).unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            antigravity_model: "gemini-4-neon-high".to_string(),
            ..Default::default()
        };

        let (tx, mut rx) = mpsc::channel(16);
        stream_antigravity_acp_with_session(
            "System prompt",
            "Hi bot",
            Some("gemini-4-neon-high"),
            None,
            &[],
            &settings,
            None,
            &tx,
        )
        .await
        .expect("stream_antigravity_acp_with_session should succeed");
        drop(tx);

        let mut collected = String::new();
        while let Some(item) = rx.recv().await {
            collected.push_str(&item.unwrap());
        }
        assert_eq!(collected, "Hello from ACP (gemini-4-neon-high, selected)");

        let _ = std::fs::remove_file(&script_path);
    }

    #[tokio::test]
    async fn test_stream_antigravity_acp_claude_parity_features() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("clankers-agy-parity-{}", uuid::Uuid::new_v4()));
        let ws1 = dir.join("ws1");
        let ws2 = dir.join("ws2");
        std::fs::create_dir_all(&ws1).unwrap();
        std::fs::create_dir_all(&ws2).unwrap();
        let script_path = dir.join("mock-agy-parity.py");
        let log_path = dir.join("recorded.json");

        let script = format!(
            r#"#!/usr/bin/env python3
import json, sys

args = sys.argv[1:]
recorded = {{"args": args, "session_new_meta": None, "mode_set": None, "prompt_text": None}}

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "protocolVersion": 1,
                "agentCapabilities": {{
                    "_meta": {{"antigravity": {{"systemPrompt": {{"append": True}}}}}}
                }}
            }}
        }})
    elif method == "session/new":
        recorded["session_new_meta"] = msg.get("params", {{}}).get("_meta")
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": "sess-parity-1"}}}})
    elif method == "session/set_mode":
        recorded["mode_set"] = msg.get("params", {{}}).get("modeId")
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{}}}})
    elif method == "session/prompt":
        prompt_items = msg.get("params", {{}}).get("prompt", [])
        recorded["prompt_text"] = prompt_items[0].get("text") if prompt_items else ""
        with open({log_path:?}, "w") as lf:
            json.dump(recorded, lf)
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": "sess-parity-1",
                "update": {{"sessionUpdate": "agent_thought_chunk", "content": {{"type": "text", "text": "thinking 1"}}}}
            }}
        }})
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": "sess-parity-1",
                "update": {{"sessionUpdate": "agent_thought_chunk", "content": {{"type": "text", "text": "thinking 2"}}}}
            }}
        }})
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": "sess-parity-1",
                "update": {{"sessionUpdate": "tool_call", "toolCallId": "tc-1", "title": "Read file", "kind": "read"}}
            }}
        }})
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": "sess-parity-1",
                "update": {{"sessionUpdate": "agent_message_chunk", "content": {{"type": "text", "text": "Final answer."}}}}
            }}
        }})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
        break
"#,
            log_path = log_path.to_string_lossy()
        );
        std::fs::write(&script_path, script).unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let mut settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            antigravity_permission_mode: "accept-edits".to_string(),
            ..Default::default()
        };

        // Explicit nonexistent working dir must fail fast before spawning
        let (tx0, _rx0) = mpsc::channel(4);
        let dir_err = stream_antigravity_acp_with_session(
            "Sys",
            "Hi",
            None,
            Some("/nonexistent/working/dir/clankers-agy"),
            &[],
            &settings,
            None,
            &tx0,
        )
        .await
        .unwrap_err();
        assert!(dir_err.contains("Working directory does not exist"));

        // Native systemPrompt.append + session/set_mode + --add-dir + thinking/tool markers
        let (tx, mut rx) = mpsc::channel(16);
        let extra = vec![ws2.to_string_lossy().to_string()];
        stream_antigravity_acp_with_session(
            "You are Builder.",
            "Implement feature X",
            None,
            Some(&ws1.to_string_lossy()),
            &extra,
            &settings,
            None,
            &tx,
        )
        .await
        .expect("parity stream_antigravity_acp_with_session should succeed");
        drop(tx);

        let mut output = String::new();
        while let Some(item) = rx.recv().await {
            output.push_str(&item.unwrap());
        }
        assert_eq!(output.matches("_[Thinking...]_").count(), 1);
        assert!(output.contains("_[Using tool: Read file]_"));
        assert!(output.contains("Final answer."));

        let recorded: Value = serde_json::from_str(&std::fs::read_to_string(&log_path).unwrap()).unwrap();
        assert_eq!(
            recorded.pointer("/session_new_meta/antigravity/systemPrompt/append").and_then(|v| v.as_str()),
            Some("You are Builder.")
        );
        assert_eq!(recorded.get("mode_set").and_then(|v| v.as_str()), Some("accept-edits"));
        assert_eq!(recorded.get("prompt_text").and_then(|v| v.as_str()), Some("Implement feature X"));
        let args: Vec<&str> = recorded["args"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(args.contains(&"--add-dir"));
        assert!(args.contains(&ws2.to_string_lossy().as_ref()));

        // Bypass mode passes --dangerously-skip-permissions
        settings.antigravity_permission_mode = "bypass".to_string();
        let (tx2, _rx2) = mpsc::channel(16);
        stream_antigravity_acp_with_session(
            "You are Builder.",
            "Quick check",
            None,
            Some(&ws1.to_string_lossy()),
            &[],
            &settings,
            None,
            &tx2,
        )
        .await
        .expect("bypass stream_antigravity_acp_with_session should succeed");
        let recorded2: Value = serde_json::from_str(&std::fs::read_to_string(&log_path).unwrap()).unwrap();
        let args2: Vec<&str> = recorded2["args"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(args2.contains(&"--dangerously-skip-permissions"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_check_antigravity_acp_handshake() {
        use std::os::unix::fs::PermissionsExt;

        let script_path = std::env::temp_dir().join(format!(
            "mock-agy-acp-{}.py",
            uuid::Uuid::new_v4()
        ));
        let script = r#"#!/usr/bin/env python3
import json, sys

if len(sys.argv) > 1 and sys.argv[1] == "--version":
    print("agy 0.9.0-mock")
    sys.exit(0)

if len(sys.argv) < 2 or sys.argv[1] != "acp":
    sys.stderr.write("expected acp subcommand\n")
    sys.exit(2)

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    if msg.get("method") == "initialize":
        send({
            "jsonrpc": "2.0",
            "id": msg.get("id"),
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "antigravity-mock", "version": "0.9.0-mock"}
            }
        })
        break
"#;
        std::fs::write(&script_path, script).unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };

        let check = check_antigravity(&settings).await;
        assert!(check.available, "expected ACP check available, got: {:?}", check);
        assert_eq!(check.active_transport, "acp");
        assert_eq!(check.version.as_deref(), Some("0.9.0-mock"));

        let _ = std::fs::remove_file(&script_path);
    }

    #[test]
    fn test_parse_acp_models_from_session_result() {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "sessionId": "sess_1",
                "models": {
                    "currentModelId": "gemini-4-neon-high",
                    "availableModels": [
                        { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" },
                        { "modelId": "gemini-pro-orchestrator-neon", "name": "Orchestrator (Neon)" },
                        { "modelId": "claude-opus-5-5-high", "name": "Claude Opus 5.5 (High)" },
                        { "modelId": "gemini-4-neon-high", "name": "Duplicate ignored" }
                    ]
                }
            }
        });
        let (current, models) = parse_acp_models_from_session_result(&payload);
        assert_eq!(current.as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gemini-4-neon-high");
        assert_eq!(models[0].name, "Gemini 4 Neon (High)");
        assert!(models[0].is_default);
        assert_eq!(models[1].id, "claude-opus-5-5-high");
        assert!(!models[1].is_default);
    }

    #[test]
    fn test_parse_antigravity_usage_json() {
        let sample = r#"{
            "conversation_id": "",
            "status": "SUCCESS",
            "response": "Quota usage",
            "command": {
                "name": "usage",
                "data": {
                    "description": "Within each group, models share a weekly limit and a 5-hour limit.",
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "description": "Models within this group: Gemini 4 Neon",
                            "buckets": [
                                {
                                    "id": "gemini-weekly",
                                    "name": "Weekly Limit Remaining",
                                    "description": "4 days, 8 hours",
                                    "window": "weekly",
                                    "remaining_fraction": 0.835,
                                    "reset_time": "2026-12-08T07:55:37Z"
                                },
                                {
                                    "id": "gemini-5h",
                                    "name": "Five Hour Limit Remaining",
                                    "window": "5h",
                                    "remaining_fraction": 1,
                                    "reset_time": "1970-01-01T00:00:00Z"
                                }
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {
                                    "id": "3p-weekly",
                                    "name": "Weekly Limit Remaining",
                                    "window": "weekly",
                                    "remaining_fraction": 0.5,
                                    "reset_time": "2026-12-06T19:25:10Z"
                                }
                            ]
                        }
                    ]
                }
            }
        }"#;

        let parsed = parse_antigravity_usage_json(sample).expect("parse usage json");
        assert!(parsed.available);
        assert!(parsed.error.is_none());
        assert_eq!(parsed.groups.len(), 2);

        let g0 = &parsed.groups[0];
        assert_eq!(g0.name, "Gemini Models");
        assert_eq!(g0.buckets.len(), 2);
        assert_eq!(g0.buckets[0].window, "weekly");
        assert!((g0.buckets[0].remaining_pct - 83.5).abs() < 0.01);
        assert!((g0.buckets[0].used_pct - 16.5).abs() < 0.01);
        assert_eq!(
            g0.buckets[0].reset_time.as_deref(),
            Some("2026-12-08T07:55:37Z")
        );

        assert_eq!(g0.buckets[1].window, "5h");
        assert!((g0.buckets[1].remaining_pct - 100.0).abs() < 0.01);
        assert!((g0.buckets[1].used_pct - 0.0).abs() < 0.01);
        assert!(g0.buckets[1].reset_time.is_none());

        let g1 = &parsed.groups[1];
        assert_eq!(g1.name, "Claude and GPT models");
        assert!((g1.buckets[0].used_pct - 50.0).abs() < 0.01);
    }

    fn pool_test_guard() -> &'static Mutex<()> {
        static GUARD: OnceLock<Mutex<()>> = OnceLock::new();
        GUARD.get_or_init(|| Mutex::new(()))
    }

    async fn evict_pool_for_bin(bin: &Path) {
        let evicted = {
            let mut pool = acp_pool().lock().await;
            let mut removed = Vec::new();
            let mut i = 0;
            while i < pool.idle.len() {
                if pool.idle[i].key.bin_path == bin {
                    removed.push(pool.idle.swap_remove(i).worker);
                } else {
                    i += 1;
                }
            }
            removed
        };
        drop(evicted);
    }

    fn write_mock_script(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, body).unwrap();
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(path, perms).unwrap();
    }

    fn warm_mock_script(log_path: &Path) -> String {
        format!(
            r#"#!/usr/bin/env python3
import json, os, sys

LOG_PATH = {log_path:?}
PID = os.getpid()
session_counter = 0

def log_event(event):
    event["pid"] = PID
    with open(LOG_PATH, "a") as f:
        f.write(json.dumps(event) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        log_event({{"method": "initialize", "id": req_id}})
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "protocolVersion": 1,
                "agentCapabilities": {{
                    "_meta": {{"antigravity": {{"systemPrompt": {{"append": True}}}}}}
                }}
            }}
        }})
    elif method == "session/new":
        session_counter += 1
        sid = f"sess-{{PID}}-{{session_counter}}"
        sys_append = (
            msg.get("params", {{}})
            .get("_meta", {{}})
            .get("antigravity", {{}})
            .get("systemPrompt", {{}})
            .get("append")
        )
        log_event({{"method": "session/new", "id": req_id, "sessionId": sid, "sysAppend": sys_append}})
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "sessionId": sid,
                "models": {{
                    "currentModelId": "flash",
                    "availableModels": [
                        {{"modelId": "flash", "name": "Flash"}},
                        {{"modelId": "pro", "name": "Pro"}}
                    ]
                }}
            }}
        }})
    elif method == "session/set_mode":
        log_event({{"method": "session/set_mode", "id": req_id, "modeId": msg.get("params", {{}}).get("modeId")}})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"ok": True}}}})
    elif method == "session/set_model":
        log_event({{"method": "session/set_model", "id": req_id, "modelId": msg.get("params", {{}}).get("modelId")}})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"ok": True}}}})
    elif method == "session/prompt":
        params = msg.get("params", {{}})
        sid = params.get("sessionId")
        items = params.get("prompt", [])
        text = items[0].get("text") if items else ""
        log_event({{"method": "session/prompt", "id": req_id, "sessionId": sid, "text": text}})
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": sid,
                "update": {{
                    "sessionUpdate": "agent_message_chunk",
                    "content": {{"type": "text", "text": f"reply:{{PID}}:{{sid}}:{{text}}"}}
                }}
            }}
        }})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
"#,
            log_path = log_path.to_string_lossy()
        )
    }

    fn read_jsonl_events(path: &Path) -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .collect()
    }

    async fn collect_stream(
        system_prompt: &str,
        full_prompt: &str,
        model: Option<&str>,
        working_dir: Option<&str>,
        settings: &AppSettings,
        session_req: Option<&AcpSessionRequest>,
    ) -> String {
        let (tx, mut rx) = mpsc::channel(32);
        stream_antigravity_acp_with_session(
            system_prompt,
            full_prompt,
            model,
            working_dir,
            &[],
            settings,
            session_req,
            &tx,
        )
        .await
        .expect("stream_antigravity_acp_with_session should succeed");
        drop(tx);
        let mut out = String::new();
        while let Some(item) = rx.recv().await {
            out.push_str(&item.unwrap());
        }
        out
    }

    #[tokio::test]
    async fn test_acp_pool_reuses_warm_process_pid_across_sequential_calls() {
        let _guard = pool_test_guard().lock().await;
        let dir = std::env::temp_dir().join(format!("clankers-acp-warm-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("mock-agy-warm.py");
        let log_path = dir.join("events.jsonl");
        write_mock_script(&script_path, &warm_mock_script(&log_path));

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            antigravity_permission_mode: "default".to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();

        let out1 = collect_stream("Sys", "First turn", None, Some(&wd), &settings, None).await;
        let out2 = collect_stream("Sys", "Second turn", None, Some(&wd), &settings, None).await;

        assert!(out1.contains("First turn"));
        assert!(out2.contains("Second turn"));

        let events = read_jsonl_events(&log_path);
        let inits: Vec<&Value> = events
            .iter()
            .filter(|e| e["method"] == "initialize")
            .collect();
        let prompts: Vec<&Value> = events
            .iter()
            .filter(|e| e["method"] == "session/prompt")
            .collect();
        assert_eq!(inits.len(), 1, "expected exactly one initialize across sequential turns");
        assert_eq!(prompts.len(), 2);
        assert_eq!(
            prompts[0]["pid"], prompts[1]["pid"],
            "expected same warm process PID to be reused"
        );

        evict_pool_for_bin(&script_path).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_acp_pool_reuses_session_and_sends_only_delta_prompt() {
        let _guard = pool_test_guard().lock().await;
        let dir = std::env::temp_dir().join(format!("clankers-acp-sess-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("mock-agy-sess.py");
        let log_path = dir.join("events.jsonl");
        write_mock_script(&script_path, &warm_mock_script(&log_path));

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            antigravity_permission_mode: "accept-edits".to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();

        let key = build_acp_session_key("dm:bot-1", Some("pro"), "You are helpful.", Some(&wd), &settings);

        let req1 = AcpSessionRequest {
            key: key.clone(),
            history_turns: vec![AcpHistoryTurn {
                id: "m1".into(),
                formatted: "Hello bot".into(),
                is_self_assistant: false,
            }],
            delta_suffix: None,
        };
        let out1 = collect_stream(
            "You are helpful.",
            "Hello bot",
            Some("pro"),
            Some(&wd),
            &settings,
            Some(&req1),
        )
        .await;
        assert!(out1.contains("Hello bot"));

        // Follow-up turn appends assistant's own reply + new user turn
        let req2 = AcpSessionRequest {
            key: key.clone(),
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "Hello bot".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "r1".into(),
                    formatted: "Assistant: Hi there!".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "What is 2 + 2?".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let out2 = collect_stream(
            "You are helpful.",
            "User: Hello bot\n\nAssistant: Hi there!\n\nUser: What is 2 + 2?",
            Some("pro"),
            Some(&wd),
            &settings,
            Some(&req2),
        )
        .await;
        assert!(out2.contains("What is 2 + 2?"));

        let events = read_jsonl_events(&log_path);
        let inits: Vec<&Value> = events.iter().filter(|e| e["method"] == "initialize").collect();
        let session_news: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/new").collect();
        let set_modes: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/set_mode").collect();
        let set_models: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/set_model").collect();
        let prompts: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/prompt").collect();

        assert_eq!(inits.len(), 1);
        assert_eq!(session_news.len(), 1, "expected session/new to be skipped on follow-up turn");
        assert_eq!(set_modes.len(), 1, "expected session/set_mode to be skipped on follow-up turn");
        assert_eq!(set_models.len(), 1, "expected session/set_model to be skipped on follow-up turn");
        assert_eq!(prompts.len(), 2);
        assert_eq!(prompts[0]["pid"], prompts[1]["pid"]);
        assert_eq!(prompts[0]["sessionId"], prompts[1]["sessionId"]);
        assert_eq!(prompts[0]["text"], "Hello bot");
        assert_eq!(
            prompts[1]["text"], "What is 2 + 2?",
            "expected only delta turn to be sent to reused session"
        );

        evict_pool_for_bin(&script_path).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_acp_pool_invalidates_session_on_prefix_model_or_system_prompt_change() {
        let _guard = pool_test_guard().lock().await;
        let dir = std::env::temp_dir().join(format!("clankers-acp-inval-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("mock-agy-inval.py");
        let log_path = dir.join("events.jsonl");
        write_mock_script(&script_path, &warm_mock_script(&log_path));

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();

        // Turn 1: baseline session
        let key1 = build_acp_session_key("dm:bot-x", Some("flash"), "Sys A", Some(&wd), &settings);
        let req1 = AcpSessionRequest {
            key: key1.clone(),
            history_turns: vec![AcpHistoryTurn {
                id: "m1".into(),
                formatted: "Original question".into(),
                is_self_assistant: false,
            }],
            delta_suffix: None,
        };
        collect_stream("Sys A", "Original question", Some("flash"), Some(&wd), &settings, Some(&req1)).await;

        // Turn 2: edited prefix (m1 content changed) -> must invalidate & send full prompt
        let req2 = AcpSessionRequest {
            key: key1.clone(),
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "EDITED question".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Follow up".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let full2 = "User: EDITED question\n\nUser: Follow up";
        collect_stream("Sys A", full2, Some("flash"), Some(&wd), &settings, Some(&req2)).await;

        // Turn 3: model changed (flash -> pro) -> must invalidate & send full prompt
        let key3 = build_acp_session_key("dm:bot-x", Some("pro"), "Sys A", Some(&wd), &settings);
        let req3 = AcpSessionRequest {
            key: key3,
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "EDITED question".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Follow up".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "m3".into(),
                    formatted: "Ask pro".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let full3 = "User: EDITED question\n\nUser: Follow up\n\nUser: Ask pro";
        collect_stream("Sys A", full3, Some("pro"), Some(&wd), &settings, Some(&req3)).await;

        // Turn 4: system prompt changed (Sys A -> Sys B) -> must invalidate & send full prompt
        let key4 = build_acp_session_key("dm:bot-x", Some("pro"), "Sys B", Some(&wd), &settings);
        let req4 = AcpSessionRequest {
            key: key4,
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "EDITED question".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Follow up".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "m3".into(),
                    formatted: "Ask pro".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "m4".into(),
                    formatted: "New sys prompt".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let full4 = "User: EDITED question\n\nUser: Follow up\n\nUser: Ask pro\n\nUser: New sys prompt";
        collect_stream("Sys B", full4, Some("pro"), Some(&wd), &settings, Some(&req4)).await;

        let events = read_jsonl_events(&log_path);
        let inits: Vec<&Value> = events.iter().filter(|e| e["method"] == "initialize").collect();
        let session_news: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/new").collect();
        let prompts: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/prompt").collect();

        assert_eq!(inits.len(), 1, "warm process should still be reused across session invalidations");
        assert_eq!(session_news.len(), 4, "each invalidation should trigger a fresh session/new");
        assert_eq!(prompts.len(), 4);
        assert_ne!(prompts[0]["sessionId"], prompts[1]["sessionId"]);
        assert_ne!(prompts[1]["sessionId"], prompts[2]["sessionId"]);
        assert_ne!(prompts[2]["sessionId"], prompts[3]["sessionId"]);
        assert_eq!(prompts[1]["text"], full2);
        assert_eq!(prompts[2]["text"], full3);
        assert_eq!(prompts[3]["text"], full4);
        assert_eq!(session_news[3]["sysAppend"], "Sys B");

        evict_pool_for_bin(&script_path).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_acp_pool_respawns_crashed_worker_and_retries_with_full_prompt() {
        let _guard = pool_test_guard().lock().await;
        let dir = std::env::temp_dir().join(format!("clankers-acp-crash-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("mock-agy-crash.py");
        let log_path = dir.join("events.jsonl");

        // Crashes on the 2nd prompt received by the same process BEFORE streaming any chunks.
        // The freshly spawned replacement worker receives prompt #1 (full_prompt) and succeeds.
        let crash_script = format!(
            r#"#!/usr/bin/env python3
import json, os, sys

LOG_PATH = {log_path:?}
PID = os.getpid()
prompt_count = 0

def log_event(event):
    event["pid"] = PID
    with open(LOG_PATH, "a") as f:
        f.write(json.dumps(event) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        log_event({{"method": "initialize"}})
        send({{
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {{
                "protocolVersion": 1,
                "agentCapabilities": {{
                    "_meta": {{"antigravity": {{"systemPrompt": {{"append": True}}}}}}
                }}
            }}
        }})
    elif method == "session/new":
        sid = f"sess-{{PID}}"
        log_event({{"method": "session/new", "sessionId": sid}})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": sid}}}})
    elif method == "session/prompt":
        prompt_count += 1
        params = msg.get("params", {{}})
        sid = params.get("sessionId")
        items = params.get("prompt", [])
        text = items[0].get("text") if items else ""
        log_event({{"method": "session/prompt", "sessionId": sid, "text": text, "attempt": prompt_count}})
        if prompt_count >= 2:
            sys.stderr.write("simulated crash on reused worker\n")
            sys.stderr.flush()
            sys.exit(1)
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": sid,
                "update": {{
                    "sessionUpdate": "agent_message_chunk",
                    "content": {{"type": "text", "text": f"ok:{{PID}}:{{text}}"}}
                }}
            }}
        }})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
"#,
            log_path = log_path.to_string_lossy()
        );
        write_mock_script(&script_path, &crash_script);

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();

        let key = build_acp_session_key("dm:bot-crash", None, "Sys", Some(&wd), &settings);
        let req1 = AcpSessionRequest {
            key: key.clone(),
            history_turns: vec![AcpHistoryTurn {
                id: "m1".into(),
                formatted: "Turn 1".into(),
                is_self_assistant: false,
            }],
            delta_suffix: None,
        };
        let out1 = collect_stream("Sys", "Turn 1", None, Some(&wd), &settings, Some(&req1)).await;
        assert!(out1.contains("Turn 1"));

        // Turn 2 hits reused worker (sends delta "Turn 2"), worker crashes before chunks ->
        // pool transparently spawns fresh worker and retries with FULL prompt!
        let req2 = AcpSessionRequest {
            key: key.clone(),
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "Turn 1".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "r1".into(),
                    formatted: "Assistant: ok".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Turn 2".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let full_prompt_2 = "User: Turn 1\n\nAssistant: ok\n\nUser: Turn 2";
        let out2 = collect_stream(
            "Sys",
            full_prompt_2,
            None,
            Some(&wd),
            &settings,
            Some(&req2),
        )
        .await;
        assert!(out2.contains(full_prompt_2));

        let events = read_jsonl_events(&log_path);
        let inits: Vec<&Value> = events.iter().filter(|e| e["method"] == "initialize").collect();
        let prompts: Vec<&Value> = events.iter().filter(|e| e["method"] == "session/prompt").collect();
        assert_eq!(inits.len(), 2, "expected fresh worker to spawn after crash");
        assert_ne!(inits[0]["pid"], inits[1]["pid"]);
        assert_eq!(prompts.len(), 3, "turn 1 + crashed delta attempt + fresh full_prompt retry");
        assert_eq!(prompts[1]["text"], "Turn 2");
        assert_eq!(prompts[2]["text"], full_prompt_2);
        assert_eq!(prompts[2]["pid"], inits[1]["pid"]);

        evict_pool_for_bin(&script_path).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_acp_pool_runs_concurrent_turns_in_parallel() {
        let _guard = pool_test_guard().lock().await;
        let dir = std::env::temp_dir().join(format!("clankers-acp-conc-{}", uuid::Uuid::new_v4()));
        let barrier_dir = dir.join("barrier");
        std::fs::create_dir_all(&barrier_dir).unwrap();
        let script_path = dir.join("mock-agy-conc.py");

        // Each process writes its PID to barrier_dir on session/prompt and waits up to 2s
        // for a second distinct PID to enter concurrently before replying.
        let conc_script = format!(
            r#"#!/usr/bin/env python3
import json, os, sys, time

BARRIER_DIR = {barrier_dir:?}
PID = os.getpid()

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"protocolVersion": 1}}}})
    elif method == "session/new":
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"sessionId": f"sess-{{PID}}"}}}})
    elif method == "session/prompt":
        params = msg.get("params", {{}})
        sid = params.get("sessionId")
        items = params.get("prompt", [])
        text = items[0].get("text") if items else ""
        marker = os.path.join(BARRIER_DIR, f"pid-{{PID}}")
        with open(marker, "w") as f:
            f.write(text)
        saw_peer = False
        deadline = time.monotonic() + 2.0
        while time.monotonic() < deadline:
            if len(os.listdir(BARRIER_DIR)) >= 2:
                saw_peer = True
                break
            time.sleep(0.02)
        send({{
            "jsonrpc": "2.0",
            "method": "session/update",
            "params": {{
                "sessionId": sid,
                "update": {{
                    "sessionUpdate": "agent_message_chunk",
                    "content": {{"type": "text", "text": f"pid={{PID}}|parallel={{saw_peer}}|{{text}}"}}
                }}
            }}
        }})
        send({{"jsonrpc": "2.0", "id": req_id, "result": {{"stopReason": "end_turn"}}}})
"#,
            barrier_dir = barrier_dir.to_string_lossy()
        );
        write_mock_script(&script_path, &conc_script);

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();

        let (out_a, out_b) = tokio::join!(
            collect_stream("Sys", "Task A", None, Some(&wd), &settings, None),
            collect_stream("Sys", "Task B", None, Some(&wd), &settings, None),
        );

        assert!(
            out_a.contains("parallel=True"),
            "Turn A did not overlap concurrently with Turn B: {out_a}"
        );
        assert!(
            out_b.contains("parallel=True"),
            "Turn B did not overlap concurrently with Turn A: {out_b}"
        );
        let pid_a = out_a.split('|').next().unwrap();
        let pid_b = out_b.split('|').next().unwrap();
        assert_ne!(pid_a, pid_b, "concurrent turns must use distinct worker processes");

        evict_pool_for_bin(&script_path).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn make_test_acp_delta_fixture() -> (CachedAcpSession, AcpSessionRequest) {
        let first_turn = AcpHistoryTurn {
            id: "m1".into(),
            formatted: "Hello".into(),
            is_self_assistant: false,
        };
        let fp = fingerprint_history_turns(std::slice::from_ref(&first_turn));
        let cached = CachedAcpSession {
            session_id: "sess-1".into(),
            last_seen_message_id: "m1".into(),
            prefix_fingerprint: fp,
            last_used: Instant::now(),
            turn_count: 1,
            estimated_tokens: 100,
        };
        let req = AcpSessionRequest {
            key: AcpSessionKey {
                scope: "dm:bot-1".into(),
                model: "pro".into(),
                system_prompt_hash: "h".into(),
                cwd: "/tmp".into(),
                perm_mode: "default".into(),
                agent: String::new(),
                minimal_customizations: false,
            },
            history_turns: vec![
                first_turn,
                AcpHistoryTurn {
                    id: "r1".into(),
                    formatted: "Assistant: Hi".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Next question".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        (cached, req)
    }

    #[test]
    fn test_acp_session_rotates_on_turn_count_threshold() {
        let (mut cached, req) = make_test_acp_delta_fixture();
        cached.turn_count = ACP_SESSION_MAX_TURNS - 1;
        assert_eq!(
            compute_delta_prompt(&cached, &req).as_deref(),
            Some("Next question"),
            "session below turn limit should reuse via delta prompt"
        );

        cached.turn_count = ACP_SESSION_MAX_TURNS;
        assert_eq!(
            compute_delta_prompt(&cached, &req),
            None,
            "session at turn limit must rotate to a fresh session"
        );
    }

    #[test]
    fn test_acp_session_rotates_on_estimated_tokens_threshold() {
        let (mut cached, req) = make_test_acp_delta_fixture();
        cached.estimated_tokens = ACP_SESSION_MAX_ESTIMATED_TOKENS - 1;
        assert_eq!(
            compute_delta_prompt(&cached, &req).as_deref(),
            Some("Next question"),
            "session below token limit should reuse via delta prompt"
        );

        cached.estimated_tokens = ACP_SESSION_MAX_ESTIMATED_TOKENS;
        assert_eq!(
            compute_delta_prompt(&cached, &req),
            None,
            "session at token limit must rotate to a fresh session"
        );
    }

    #[tokio::test]
    async fn test_evict_acp_sessions_by_scope_prefix() {
        let _guard = pool_test_guard().lock().await;
        let dir = std::env::temp_dir().join(format!("clankers-acp-evict-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("mock-agy-evict.py");
        let log_path = dir.join("events.jsonl");
        write_mock_script(&script_path, &warm_mock_script(&log_path));

        let settings = AppSettings {
            antigravity_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();

        // Populate warm worker with multiple DM and thread scopes.
        let scopes = [
            "dm:bot-1",
            "dm:bot-2",
            "thread:t1:bot-a",
            "thread:t1:bot-b",
            "thread:t2:bot-a",
        ];
        for (i, scope) in scopes.iter().enumerate() {
            let key = build_acp_session_key(*scope, Some("pro"), "Sys", Some(&wd), &settings);
            let req = AcpSessionRequest {
                key,
                history_turns: vec![AcpHistoryTurn {
                    id: format!("m{i}"),
                    formatted: format!("Turn for {scope}"),
                    is_self_assistant: false,
                }],
                delta_suffix: None,
            };
            let _ = collect_stream(
                "Sys",
                &format!("Turn for {scope}"),
                Some("pro"),
                Some(&wd),
                &settings,
                Some(&req),
            )
            .await;
        }

        // Exact DM eviction removes only dm:bot-1.
        let evicted_dm = evict_acp_sessions_by_scope_prefix("dm:bot-1").await;
        assert_eq!(evicted_dm, 1);

        // Thread prefix eviction removes both bots in thread t1, leaving t2 and dm:bot-2 intact.
        let evicted_thread = evict_acp_sessions_by_scope_prefix("thread:t1:").await;
        assert_eq!(evicted_thread, 2);

        // Verify remaining scopes in the idle worker.
        {
            let pool = acp_pool().lock().await;
            let remaining_scopes: HashSet<String> = pool
                .idle
                .iter()
                .filter(|entry| entry.key.bin_path == script_path)
                .flat_map(|entry| entry.worker.sessions.keys().map(|k| k.scope.clone()))
                .collect();
            assert!(!remaining_scopes.contains("dm:bot-1"));
            assert!(!remaining_scopes.contains("thread:t1:bot-a"));
            assert!(!remaining_scopes.contains("thread:t1:bot-b"));
            assert!(remaining_scopes.contains("dm:bot-2"));
            assert!(remaining_scopes.contains("thread:t2:bot-a"));
        }

        // Re-evicting already-evicted scopes returns 0.
        assert_eq!(evict_acp_sessions_by_scope_prefix("dm:bot-1").await, 0);
        assert_eq!(evict_acp_sessions_by_scope_prefix("thread:t1:").await, 0);

        evict_pool_for_bin(&script_path).await;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_acp_agent_and_minimal_customizations_args_and_key_isolation() {
        let base_pool = AcpPoolKey {
            bin_path: PathBuf::from("agy"),
            cwd: PathBuf::from("/tmp"),
            perm_mode: "default".into(),
            skip_permissions: false,
            agent: String::new(),
            minimal_customizations: false,
            sorted_extra_dirs: vec![],
        };
        let base_args: Vec<String> = build_acp_spawn_args(&base_pool)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(base_args, vec!["acp"]);

        let agent_pool = AcpPoolKey {
            agent: "lean-coder".into(),
            ..base_pool.clone()
        };
        let agent_args: Vec<String> = build_acp_spawn_args(&agent_pool)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(agent_args, vec!["acp", "--agent", "lean-coder"]);
        assert_ne!(base_pool, agent_pool);

        let minimal_pool = AcpPoolKey {
            minimal_customizations: true,
            ..base_pool.clone()
        };
        let minimal_args: Vec<String> = build_acp_spawn_args(&minimal_pool)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            minimal_args,
            vec!["acp", "--include-default-customizations=false"]
        );
        assert_ne!(base_pool, minimal_pool);
        assert_ne!(agent_pool, minimal_pool);

        let both_pool = AcpPoolKey {
            agent: "lean-coder".into(),
            minimal_customizations: true,
            ..base_pool.clone()
        };
        let both_args: Vec<String> = build_acp_spawn_args(&both_pool)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            both_args,
            vec![
                "acp",
                "--agent",
                "lean-coder",
                "--include-default-customizations=false",
            ]
        );

        // Session keys must also isolate when agent or minimal_customizations change.
        let mut s_default = AppSettings::default();
        let k_default = build_acp_session_key("dm:bot-1", Some("pro"), "Sys", Some("/tmp"), &s_default);

        s_default.antigravity_agent = "  lean-coder  ".into();
        let k_agent = build_acp_session_key("dm:bot-1", Some("pro"), "Sys", Some("/tmp"), &s_default);
        assert_ne!(k_default, k_agent);
        assert_eq!(k_agent.agent, "lean-coder");

        s_default.antigravity_minimal_customizations = true;
        let k_both = build_acp_session_key("dm:bot-1", Some("pro"), "Sys", Some("/tmp"), &s_default);
        assert_ne!(k_agent, k_both);
        assert!(k_both.minimal_customizations);
    }

    #[test]
    fn test_build_claude_code_args_with_resume_modes() {
        let settings = AppSettings::default();

        // Stateless mode emits --no-session-persistence and never --resume
        let stateless = build_claude_code_args_with_resume(
            "Be brief",
            Some("sonnet"),
            &[],
            &settings,
            Some("sess-ignored"),
            true,
        );
        assert!(stateless.iter().any(|a| a == "--no-session-persistence"));
        assert!(!stateless.iter().any(|a| a == "--resume"));

        // Persistent fresh session omits --no-session-persistence and --resume
        let persistent_fresh = build_claude_code_args_with_resume(
            "Be brief",
            Some("sonnet"),
            &[],
            &settings,
            None,
            false,
        );
        assert!(!persistent_fresh.iter().any(|a| a == "--no-session-persistence"));
        assert!(!persistent_fresh.iter().any(|a| a == "--resume"));

        // Persistent resumed session omits --no-session-persistence and emits --resume <sid>
        let resumed = build_claude_code_args_with_resume(
            "Be brief",
            Some("sonnet"),
            &[],
            &settings,
            Some("  sess-abc-123  "),
            false,
        );
        assert!(!resumed.iter().any(|a| a == "--no-session-persistence"));
        assert!(resumed.windows(2).any(|w| w == ["--resume", "sess-abc-123"]));

        // Blank resume id is treated as fresh persistent session
        let blank_resume = build_claude_code_args_with_resume(
            "Be brief",
            Some("sonnet"),
            &[],
            &settings,
            Some("   "),
            false,
        );
        assert!(!blank_resume.iter().any(|a| a == "--no-session-persistence"));
        assert!(!blank_resume.iter().any(|a| a == "--resume"));
    }

    #[test]
    fn test_extract_claude_session_id() {
        assert_eq!(
            extract_claude_session_id(&json!({"type": "result", "session_id": "sess-42"})),
            Some("sess-42".to_string())
        );
        assert_eq!(
            extract_claude_session_id(&json!({"type": "system", "session_id": "  sess-trim  "})),
            Some("sess-trim".to_string())
        );
        assert_eq!(
            extract_claude_session_id(&json!({"type": "result", "session_id": "   "})),
            None
        );
        assert_eq!(
            extract_claude_session_id(&json!({"type": "result"})),
            None
        );
    }

    #[test]
    fn test_claude_session_rotates_on_turn_and_token_thresholds() {
        let first_turn = AcpHistoryTurn {
            id: "c1".into(),
            formatted: "Hello Claude".into(),
            is_self_assistant: false,
        };
        let fp = fingerprint_history_turns(std::slice::from_ref(&first_turn));
        let mut cached = CachedClaudeSession {
            session_id: "claude-sess-1".into(),
            last_seen_message_id: "c1".into(),
            prefix_fingerprint: fp,
            model: "sonnet".into(),
            system_prompt_hash: hash_acp_text("Sys"),
            cwd: "/tmp".into(),
            minimal_mode: false,
            permission_mode: "default".into(),
            turn_count: CLAUDE_SESSION_MAX_TURNS - 1,
            live_tokens: CLAUDE_SESSION_MAX_TOKENS - 1,
        };
        let req = ClaudeSessionRequest {
            scope: "dm:claude-rot".into(),
            history_turns: vec![
                first_turn,
                AcpHistoryTurn {
                    id: "r1".into(),
                    formatted: "Assistant: Hi".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "c2".into(),
                    formatted: "Next question".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };

        assert_eq!(
            compute_claude_delta_prompt(&cached, &req).as_deref(),
            Some("Next question")
        );

        cached.turn_count = CLAUDE_SESSION_MAX_TURNS;
        assert_eq!(compute_claude_delta_prompt(&cached, &req), None);

        cached.turn_count = 1;
        cached.live_tokens = CLAUDE_SESSION_MAX_TOKENS;
        assert_eq!(compute_claude_delta_prompt(&cached, &req), None);
    }

    #[tokio::test]
    async fn test_claude_session_resume_retry_telemetry_and_eviction() {
        let dir = std::env::temp_dir().join(format!(
            "clankers-claude-sess-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("mock-claude-sess.py");
        let log_path = dir.join("claude-events.jsonl");
        let fail_flag_path = dir.join("fail-next-resume");

        let script = format!(
            r#"#!/usr/bin/env python3
import json, os, sys

LOG_PATH = {log_path:?}
FAIL_FLAG = {fail_flag:?}
prompt = sys.stdin.read()
args = sys.argv[1:]
resume_sid = None
if "--resume" in args:
    idx = args.index("--resume")
    if idx + 1 < len(args):
        resume_sid = args[idx + 1]
no_persist = "--no-session-persistence" in args

with open(LOG_PATH, "a") as f:
    f.write(json.dumps({{
        "resume": resume_sid,
        "no_persist": no_persist,
        "prompt": prompt,
    }}) + "\n")

if resume_sid and os.path.exists(FAIL_FLAG):
    os.remove(FAIL_FLAG)
    sys.stderr.write("session expired\n")
    sys.exit(1)

sid = resume_sid if resume_sid else f"csess-{{os.getpid()}}"
tokens = 2400 if resume_sid else 1200
print(json.dumps({{"type": "system", "session_id": sid}}), flush=True)
print(json.dumps({{
    "type": "stream_event",
    "event": {{"type": "content_block_delta", "delta": {{"type": "text_delta", "text": f"reply:{{sid}}:{{prompt}}"}}}}
}}), flush=True)
print(json.dumps({{
    "type": "result",
    "is_error": False,
    "session_id": sid,
    "usage": {{"input_tokens": tokens, "cache_read_input_tokens": 300}}
}}), flush=True)
"#,
            log_path = log_path.to_string_lossy(),
            fail_flag = fail_flag_path.to_string_lossy(),
        );
        write_mock_script(&script_path, &script);

        let settings = AppSettings {
            claude_cli_path: script_path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let wd = dir.to_string_lossy().to_string();
        let scope = format!("dm:claude-test-{}", uuid::Uuid::new_v4());

        // Turn 1: fresh persistent session
        let req1 = ClaudeSessionRequest {
            scope: scope.clone(),
            history_turns: vec![AcpHistoryTurn {
                id: "m1".into(),
                formatted: "Hello".into(),
                is_self_assistant: false,
            }],
            delta_suffix: None,
        };
        let (tx1, mut rx1) = mpsc::channel(16);
        stream_claude_code_with_session(
            "Sys",
            "Hello",
            Some("sonnet"),
            Some(&wd),
            &[],
            &settings,
            Some(&req1),
            &tx1,
        )
        .await
        .unwrap();
        drop(tx1);
        let mut out1 = String::new();
        while let Some(item) = rx1.recv().await {
            out1.push_str(&item.unwrap());
        }
        assert!(out1.contains("Hello"));

        let usage1 = get_scope_context_usage(&scope).await;
        assert_eq!(usage1.active_tokens, 1500);
        assert_eq!(usage1.source, "claude_live");
        assert_eq!(usage1.turns, 1);

        // Turn 2: cache hit -> --resume with delta prompt only
        let req2 = ClaudeSessionRequest {
            scope: scope.clone(),
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "Hello".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "r1".into(),
                    formatted: "Assistant: Hi".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Follow up".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let (tx2, mut rx2) = mpsc::channel(16);
        stream_claude_code_with_session(
            "Sys",
            "User: Hello\n\nAssistant: Hi\n\nUser: Follow up",
            Some("sonnet"),
            Some(&wd),
            &[],
            &settings,
            Some(&req2),
            &tx2,
        )
        .await
        .unwrap();
        drop(tx2);
        let mut out2 = String::new();
        while let Some(item) = rx2.recv().await {
            out2.push_str(&item.unwrap());
        }
        assert!(out2.contains("Follow up"));

        let usage2 = get_scope_context_usage(&scope).await;
        assert_eq!(usage2.active_tokens, 2700);
        assert_eq!(usage2.source, "claude_live");
        assert_eq!(usage2.turns, 2);

        // Turn 3: resumed call fails with zero emitted chunks -> evicts & retries fresh with full_prompt
        std::fs::write(&fail_flag_path, "1").unwrap();
        let req3 = ClaudeSessionRequest {
            scope: scope.clone(),
            history_turns: vec![
                AcpHistoryTurn {
                    id: "m1".into(),
                    formatted: "Hello".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "r1".into(),
                    formatted: "Assistant: Hi".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "m2".into(),
                    formatted: "Follow up".into(),
                    is_self_assistant: false,
                },
                AcpHistoryTurn {
                    id: "r2".into(),
                    formatted: "Assistant: Sure".into(),
                    is_self_assistant: true,
                },
                AcpHistoryTurn {
                    id: "m3".into(),
                    formatted: "Third turn".into(),
                    is_self_assistant: false,
                },
            ],
            delta_suffix: None,
        };
        let full3 = "User: Hello\n\nUser: Follow up\n\nUser: Third turn";
        let (tx3, mut rx3) = mpsc::channel(16);
        stream_claude_code_with_session(
            "Sys",
            full3,
            Some("sonnet"),
            Some(&wd),
            &[],
            &settings,
            Some(&req3),
            &tx3,
        )
        .await
        .unwrap();
        drop(tx3);
        let mut out3 = String::new();
        while let Some(item) = rx3.recv().await {
            out3.push_str(&item.unwrap());
        }
        assert!(out3.contains(full3));

        let events = read_jsonl_events(&log_path);
        assert_eq!(events.len(), 4, "turn1 + turn2 resume + turn3 failed resume + turn3 fresh retry");
        assert_eq!(events[0]["no_persist"], false);
        assert!(events[0]["resume"].is_null());
        assert_eq!(events[0]["prompt"], "Hello");
        assert!(events[1]["resume"].as_str().unwrap().starts_with("csess-"));
        assert_eq!(events[1]["prompt"], "Follow up");
        assert_eq!(events[2]["resume"], events[1]["resume"]);
        assert_eq!(events[2]["prompt"], "Third turn");
        assert!(events[3]["resume"].is_null());
        assert_eq!(events[3]["prompt"], full3);

        // Eviction clears both CLAUDE_SESSIONS and LIVE_SCOPE_USAGE
        let evicted = evict_acp_sessions_by_scope_prefix(&scope).await;
        assert_eq!(evicted, 1);
        let usage_after = get_scope_context_usage(&scope).await;
        assert_eq!(usage_after.active_tokens, 0);
        assert_eq!(usage_after.source, "none");
        assert_eq!(usage_after.turns, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_scope_context_usage_prefix_max_and_eviction() {
        let prefix = format!("thread:usage-{}:", uuid::Uuid::new_v4());
        let bot_a = format!("{prefix}bot-a");
        let bot_b = format!("{prefix}bot-b");

        let empty = get_scope_context_usage(&prefix).await;
        assert_eq!(empty.active_tokens, 0);
        assert_eq!(empty.source, "none");
        assert_eq!(empty.turns, 0);

        record_live_scope_usage(&bot_a, 1800, "acp_estimated", 2).await;
        record_live_scope_usage(&bot_b, 9200, "claude_live", 4).await;

        let best = get_scope_context_usage(&prefix).await;
        assert_eq!(best.active_tokens, 9200);
        assert_eq!(best.source, "claude_live");
        assert_eq!(best.turns, 4);

        let exact_a = get_scope_context_usage(&bot_a).await;
        assert_eq!(exact_a.active_tokens, 1800);
        assert_eq!(exact_a.source, "acp_estimated");
        assert_eq!(exact_a.turns, 2);

        let _ = evict_acp_sessions_by_scope_prefix(&prefix).await;
        let cleared = get_scope_context_usage(&prefix).await;
        assert_eq!(cleared.active_tokens, 0);
        assert_eq!(cleared.source, "none");
        assert_eq!(cleared.turns, 0);
    }

    #[test]
    fn test_match_acp_available_model_neon_hydrogen_and_legacy_aliases() {
        let resp = json!({
            "result": {
                "models": {
                    "currentModelId": "other-default",
                    "availableModels": [
                        { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" },
                        { "modelId": "gemini-4-hydrogen", "name": "Gemini 4 Hydrogen" }
                    ]
                }
            }
        });
        assert_eq!(
            match_acp_available_model(&resp, "neon").as_deref(),
            Some("gemini-4-neon-high")
        );
        assert_eq!(
            match_acp_available_model(&resp, "hydrogen").as_deref(),
            Some("gemini-4-hydrogen")
        );
        assert_eq!(
            match_acp_available_model(&resp, "pro").as_deref(),
            Some("gemini-4-neon-high")
        );
        assert_eq!(
            match_acp_available_model(&resp, "flash").as_deref(),
            Some("gemini-4-hydrogen")
        );
        assert_eq!(
            match_acp_available_model(&resp, "flash_lite").as_deref(),
            Some("gemini-4-hydrogen")
        );
    }

    #[test]
    fn test_parse_acp_modes_from_session_result_and_claude_defaults() {
        let resp = json!({
            "result": {
                "modes": {
                    "currentModeId": "default",
                    "availableModes": [
                        { "id": "default", "name": "Default", "description": "Ask first." },
                        { "id": "accept-edits", "name": "Accept edits", "description": "Auto edits." },
                        { "id": "auto", "name": "Auto", "description": "Auto safe." },
                        { "id": "auto", "name": "Duplicate ignored", "description": "dup" },
                        { "id": "plan", "name": "Plan", "description": "Plan first." }
                    ]
                }
            }
        });
        let modes = parse_acp_modes_from_session_result(&resp);
        let ids: Vec<&str> = modes.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["default", "accept-edits", "auto", "plan", "bypass"]);
        assert_eq!(modes.last().unwrap().name, "Turbo");

        let fallback = parse_acp_modes_from_session_result(&json!({ "result": {} }));
        assert_eq!(fallback.len(), 5);
        assert_eq!(fallback.last().unwrap().id, "bypass");

        let claude = list_claude_code_models(&AppSettings::default());
        let claude_ids: Vec<&str> = claude
            .permission_modes
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!(
            claude_ids,
            vec![
                "default",
                "acceptEdits",
                "auto",
                "plan",
                "dontAsk",
                "bypassPermissions"
            ]
        );
    }

    #[test]
    fn test_split_claude_model_and_effort_and_static_models_order() {
        assert_eq!(
            split_claude_model_and_effort("fable-xhigh"),
            ("fable".to_string(), Some("xhigh".to_string()))
        );
        assert_eq!(
            split_claude_model_and_effort("opus-max"),
            ("opus".to_string(), Some("max".to_string()))
        );
        assert_eq!(
            split_claude_model_and_effort("sonnet"),
            ("sonnet".to_string(), None)
        );
        assert!(is_frontier_claude_model(Some("fable-high")));
        assert!(is_frontier_claude_model(Some("opus-xhigh")));

        let group = list_claude_code_models(&AppSettings::default());
        let ids: Vec<&str> = group.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids[0], "fable-low");
        assert_eq!(ids[4], "fable-max");
        assert_eq!(ids[5], "opus-low");
        assert_eq!(ids[10], "sonnet-low");
        assert_eq!(ids[15], "haiku-low");
        assert_eq!(ids.len(), 20);
    }

    #[test]
    fn test_parse_claude_acp_models_from_session_result() {
        let resp = json!({
            "result": {
                "configOptions": [
                    {
                        "id": "model",
                        "currentValue": "opus",
                        "options": [
                            { "value": "default", "name": "Default (recommended)" },
                            {
                                "value": "opus",
                                "name": "Opus 5.5",
                                "_meta": { "jetbrains": { "air": { "reasoningEfforts": { "values": ["low", "medium", "high", "xhigh", "max"], "recommended": "medium" } } } }
                            },
                            {
                                "value": "fable",
                                "name": "Fable 5.2",
                                "_meta": { "jetbrains": { "air": { "reasoningEfforts": { "values": ["low", "medium", "high", "xhigh", "max"], "recommended": "medium" } } } }
                            },
                            {
                                "value": "sonnet",
                                "name": "Sonnet 5.5",
                                "_meta": { "jetbrains": { "air": { "reasoningEfforts": { "values": ["low", "medium", "high", "xhigh", "max"], "recommended": "medium" } } } }
                            },
                            {
                                "value": "haiku",
                                "name": "Haiku 5.5",
                                "_meta": { "jetbrains": { "air": { "reasoningEfforts": { "values": ["low", "medium", "high"], "recommended": "medium" } } } }
                            }
                        ]
                    }
                ]
            }
        });

        let (current, models, _) =
            parse_claude_acp_models_from_session_result(&resp, &AppSettings::default()).unwrap();
        assert_eq!(current.as_deref(), Some("opus-medium"));
        assert_eq!(models[0].id, "fable-low");
        assert_eq!(models[0].name, "Claude Fable 5.2 (Low)");
        assert_eq!(models[5].id, "opus-low");
        assert_eq!(models[10].id, "sonnet-low");
        assert_eq!(models[15].id, "haiku-low");
        assert_eq!(models.len(), 18);

        let mut custom_settings = AppSettings::default();
        custom_settings.claude_model = "sonnet".to_string();
        let (custom_current, _, _) =
            parse_claude_acp_models_from_session_result(&resp, &custom_settings).unwrap();
        assert_eq!(custom_current.as_deref(), Some("sonnet-medium"));
    }

    #[test]
    fn test_parse_claude_acp_quota_pools_and_rate_limit_info() {
        let future = (Utc::now() + chrono::Duration::hours(4)).to_rfc3339();
        let future_week = (Utc::now() + chrono::Duration::days(5)).to_rfc3339();
        let quota_resp = json!({
            "result": {
                "pools": [
                    {
                        "poolId": "plan",
                        "label": "Plan usage",
                        "state": "available",
                        "meters": [
                            {
                                "meterId": "five_hour",
                                "label": "5-hour limit",
                                "usedPercent": 12.0,
                                "window": "PT5H",
                                "resetsAt": future,
                                "status": "ok"
                            },
                            {
                                "meterId": "seven_day",
                                "label": "Weekly limit",
                                "usedPercent": 25.0,
                                "window": "P7D",
                                "resetsAt": future_week,
                                "status": "ok"
                            }
                        ]
                    },
                    {
                        "poolId": "extra_usage",
                        "label": "Extra usage",
                        "state": "available",
                        "meters": [
                            { "meterId": "monthly_cap", "label": "Monthly spend limit", "status": "ok" }
                        ]
                    }
                ]
            }
        });

        let parsed = parse_claude_acp_quota_pools(&quota_resp).unwrap();
        assert!(parsed.available);
        assert_eq!(parsed.groups.len(), 1);
        assert_eq!(parsed.groups[0].name, "Claude");
        assert_eq!(parsed.groups[0].buckets.len(), 2);
        assert_eq!(parsed.groups[0].buckets[0].id, "claude-5h");
        assert_eq!(parsed.groups[0].buckets[0].used_pct, 12.0);
        assert_eq!(parsed.groups[0].buckets[1].id, "claude-weekly");
        assert_eq!(parsed.groups[0].buckets[1].used_pct, 25.0);

        let future_ts = (Utc::now() + chrono::Duration::hours(3)).timestamp();
        let rl_info = json!({
            "status": "allowed",
            "rateLimitType": "five_hour",
            "resetsAt": future_ts,
            "unifiedWindows": {
                "five_hour": { "utilization": 0.18, "resetsAt": future_ts, "status": "allowed" },
                "seven_day": { "utilization": 0.42, "resetsAt": future_ts + 86400, "status": "allowed" }
            }
        });
        let from_rl = parse_claude_rate_limit_info(&rl_info).unwrap();
        assert_eq!(from_rl.groups[0].buckets.len(), 2);
        assert_eq!(from_rl.groups[0].buckets[0].id, "claude-weekly");
        assert!((from_rl.groups[0].buckets[0].used_pct - 42.0).abs() < 0.01);
        assert_eq!(from_rl.groups[0].buckets[1].id, "claude-5h");
        assert!((from_rl.groups[0].buckets[1].used_pct - 18.0).abs() < 0.01);
    }
}
