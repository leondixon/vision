use crate::models::{
    AppSettings, IntegrationCheck, IntegrationsModelsResponse, IntegrationsStatusResponse,
    ProviderModelOption, ProviderModelsGroup,
};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, RwLock};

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

pub fn resolve_claude_binary(settings: &AppSettings) -> Option<PathBuf> {
    let custom = settings.claude_cli_path.trim();
    if !custom.is_empty() {
        if let Some(p) = find_in_path(custom) {
            return Some(p);
        }
    }
    if let Some(p) = find_in_path("claude") {
        return Some(p);
    }
    let mut fallbacks = vec![
        PathBuf::from("/opt/homebrew/bin/claude"),
        PathBuf::from("/usr/local/bin/claude"),
    ];
    if let Some(home) = dirs::home_dir() {
        fallbacks.push(home.join(".local/bin/claude"));
    }
    for cand in fallbacks {
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

pub fn resolve_pi_binary(settings: &AppSettings) -> Option<PathBuf> {
    let custom = settings.pi_cli_path.trim();
    if !custom.is_empty() {
        if let Some(p) = find_in_path(custom) {
            return Some(p);
        }
    }
    if let Some(p) = find_in_path("pi") {
        return Some(p);
    }
    let mut fallbacks = vec![
        PathBuf::from("/opt/homebrew/bin/pi"),
        PathBuf::from("/usr/local/bin/pi"),
    ];
    if let Some(home) = dirs::home_dir() {
        fallbacks.push(home.join(".local/bin/pi"));
        fallbacks.push(home.join(".bun/bin/pi"));
    }
    for cand in fallbacks {
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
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

const STREAM_TIMEOUT_SECS: u64 = 180;

pub fn is_valid_claude_model(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    if m.is_empty() || m.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    // Accept direct Anthropic IDs, aliases (sonnet/opus/haiku + [1m]),
    // AWS Bedrock IDs/ARNs, Google Vertex AI IDs, and custom Anthropic gateway IDs.
    m.contains("claude")
        || m.contains("anthropic")
        || m.starts_with("arn:aws:bedrock:")
        || m == "sonnet"
        || m == "opus"
        || m == "haiku"
        || m.starts_with("sonnet[")
        || m.starts_with("opus[")
        || m.starts_with("haiku[")
}

fn resolve_working_dir(bot_dir: Option<&str>, settings_dir: &str) -> Option<PathBuf> {
    if let Some(d) = bot_dir {
        let trimmed = d.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    let trimmed = settings_dir.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_dir() {
            return Some(p);
        }
    }
    None
}

fn validate_explicit_working_dir(working_dir: Option<&str>) -> Result<(), String> {
    if let Some(d) = working_dir {
        let trimmed = d.trim();
        if !trimmed.is_empty() && !Path::new(trimmed).is_dir() {
            return Err(format!("Working directory does not exist: {}", trimmed));
        }
    }
    Ok(())
}

pub async fn check_claude_code(settings: &AppSettings) -> IntegrationCheck {
    match resolve_claude_binary(settings) {
        Some(bin) => match run_version_check(&bin).await {
            Ok(version) => IntegrationCheck {
                id: "claude_code".to_string(),
                name: "Claude Code".to_string(),
                available: true,
                active_transport: "cli".to_string(),
                version: Some(version.clone()),
                detail: format!("Claude Code CLI ready ({})", version),
                binary_path: Some(bin.to_string_lossy().to_string()),
            },
            Err(err) => IntegrationCheck {
                id: "claude_code".to_string(),
                name: "Claude Code".to_string(),
                available: false,
                active_transport: "none".to_string(),
                version: None,
                detail: format!("Found binary at {} but version check failed: {}", bin.display(), err),
                binary_path: Some(bin.to_string_lossy().to_string()),
            },
        },
        None => IntegrationCheck {
            id: "claude_code".to_string(),
            name: "Claude Code".to_string(),
            available: false,
            active_transport: "none".to_string(),
            version: None,
            detail: "Claude Code CLI not found. Install `claude` or set its path in Settings → Integrations.".to_string(),
            binary_path: None,
        },
    }
}

pub async fn stream_claude_code(
    system_prompt: &str,
    prompt: &str,
    model: Option<&str>,
    working_dir: Option<&str>,
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let bin = resolve_claude_binary(settings).ok_or_else(|| {
        "Claude Code CLI not found. Install `claude` or configure its path in Settings → Integrations.".to_string()
    })?;

    validate_explicit_working_dir(working_dir)?;

    let mut cmd = Command::new(&bin);
    cmd.arg("-p")
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--include-partial-messages");

    if !system_prompt.trim().is_empty() {
        cmd.arg("--append-system-prompt").arg(system_prompt);
    }

    if let Some(m) = model {
        if is_valid_claude_model(m) {
            cmd.arg("--model").arg(m.trim());
        }
    }

    let perm = settings.claude_permission_mode.trim();
    if !perm.is_empty() && perm != "default" {
        cmd.arg("--permission-mode").arg(perm);
    }

    if let Some(dir) = resolve_working_dir(working_dir, &settings.claude_working_dir) {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn Claude Code CLI ({}): {e}", bin.display()))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture Claude Code stdout".to_string())?;
    let stderr = child.stderr.take();

    let stderr_task = tokio::spawn(async move {
        let mut err_buf = String::new();
        if let Some(se) = stderr {
            let mut reader = BufReader::new(se).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if !err_buf.is_empty() {
                    err_buf.push('\n');
                }
                err_buf.push_str(&line);
            }
        }
        err_buf
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut emitted_via_delta = false;
    let mut emitted_any = false;
    let mut error_message: Option<String> = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(STREAM_TIMEOUT_SECS);
    let mut timed_out = false;

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            timed_out = true;
            break;
        }
        let next = tokio::time::timeout(remaining, lines.next_line()).await;
        let line = match next {
            Ok(Ok(Some(l))) => l,
            Ok(Ok(None)) => break,
            Ok(Err(e)) => {
                error_message = Some(format!("Failed reading Claude Code stdout: {e}"));
                break;
            }
            Err(_) => {
                timed_out = true;
                break;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        let msg_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match msg_type {
            "stream_event" => {
                let event = v.get("event");
                let event_type = event
                    .and_then(|e| e.get("type"))
                    .and_then(|t| t.as_str())
                    .unwrap_or("");
                if event_type == "content_block_start" {
                    if let Some(cb) = event.and_then(|e| e.get("content_block")) {
                        match cb.get("type").and_then(|t| t.as_str()) {
                            Some("tool_use") => {
                                let name = cb
                                    .get("name")
                                    .and_then(|n| n.as_str())
                                    .unwrap_or("tool");
                                emitted_via_delta = true;
                                emitted_any = true;
                                if tx
                                    .send(Ok(format!("\n_[Using tool: {}]_\n", name)))
                                    .await
                                    .is_err()
                                {
                                    let _ = child.kill().await;
                                    return Ok(());
                                }
                            }
                            Some("thinking") => {
                                emitted_via_delta = true;
                                emitted_any = true;
                                if tx.send(Ok("\n_[Thinking...]_\n".to_string())).await.is_err() {
                                    let _ = child.kill().await;
                                    return Ok(());
                                }
                            }
                            _ => {}
                        }
                    }
                } else if let Some(text) = event
                    .and_then(|e| e.get("delta"))
                    .and_then(|d| d.get("text"))
                    .and_then(|t| t.as_str())
                {
                    if !text.is_empty() {
                        emitted_via_delta = true;
                        emitted_any = true;
                        if tx.send(Ok(text.to_string())).await.is_err() {
                            let _ = child.kill().await;
                            return Ok(());
                        }
                    }
                }
            }
            "assistant" => {
                if !emitted_via_delta {
                    if let Some(content) = v
                        .get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(|c| c.as_array())
                    {
                        for block in content {
                            match block.get("type").and_then(|t| t.as_str()) {
                                Some("text") => {
                                    if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                                        if !text.is_empty() {
                                            emitted_any = true;
                                            if tx.send(Ok(text.to_string())).await.is_err() {
                                                let _ = child.kill().await;
                                                return Ok(());
                                            }
                                        }
                                    }
                                }
                                Some("tool_use") => {
                                    let name = block
                                        .get("name")
                                        .and_then(|n| n.as_str())
                                        .unwrap_or("tool");
                                    emitted_any = true;
                                    if tx
                                        .send(Ok(format!("\n_[Using tool: {}]_\n", name)))
                                        .await
                                        .is_err()
                                    {
                                        let _ = child.kill().await;
                                        return Ok(());
                                    }
                                }
                                Some("thinking") => {
                                    emitted_any = true;
                                    if tx
                                        .send(Ok("\n_[Thinking...]_\n".to_string()))
                                        .await
                                        .is_err()
                                    {
                                        let _ = child.kill().await;
                                        return Ok(());
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            "result" => {
                let is_error = v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false);
                if is_error {
                    let msg = v
                        .get("result")
                        .and_then(|r| r.as_str())
                        .unwrap_or("Claude Code returned an error")
                        .to_string();
                    error_message = Some(msg);
                } else if !emitted_any {
                    if let Some(text) = v.get("result").and_then(|r| r.as_str()) {
                        if !text.is_empty() {
                            emitted_any = true;
                            let _ = tx.send(Ok(text.to_string())).await;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if timed_out {
        let _ = child.kill().await;
        let _ = child.wait().await;
        let stderr_text = stderr_task.await.unwrap_or_default();
        let mut msg = format!(
            "Claude Code CLI timed out after {} seconds",
            STREAM_TIMEOUT_SECS
        );
        if !stderr_text.trim().is_empty() {
            msg.push_str(&format!(": {}", stderr_text.trim()));
        }
        return Err(msg);
    }

    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    let status = match tokio::time::timeout(remaining, child.wait()).await {
        Ok(Ok(st)) => st,
        Ok(Err(e)) => return Err(format!("Failed waiting on Claude Code CLI: {e}")),
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            let stderr_text = stderr_task.await.unwrap_or_default();
            let mut msg = format!(
                "Claude Code CLI timed out after {} seconds while exiting",
                STREAM_TIMEOUT_SECS
            );
            if !stderr_text.trim().is_empty() {
                msg.push_str(&format!(": {}", stderr_text.trim()));
            }
            return Err(msg);
        }
    };
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = error_message {
        return Err(err);
    }

    if !status.success() {
        let detail = if !stderr_text.trim().is_empty() {
            format!(
                "Claude Code exited with status {}: {}",
                status,
                stderr_text.trim()
            )
        } else {
            format!("Claude Code exited with status {}", status)
        };
        return Err(detail);
    }

    Ok(())
}

// ============================================================================
// Anthropic API Integration Check
// ============================================================================

fn resolve_anthropic_api_key(settings: &AppSettings) -> (String, &'static str) {
    if let Some(k) = settings.provider_keys.get("anthropic") {
        let trimmed = k.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), "Settings");
        }
    }
    if settings.provider == "anthropic" && !settings.api_key.trim().is_empty() {
        return (settings.api_key.trim().to_string(), "Settings");
    }
    if let Ok(env_key) = env::var("ANTHROPIC_API_KEY") {
        let trimmed = env_key.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), "ANTHROPIC_API_KEY");
        }
    }
    (String::new(), "")
}

fn resolve_anthropic_base_url(settings: &AppSettings) -> String {
    if let Some(u) = settings.provider_base_urls.get("anthropic") {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if settings.provider == "anthropic" && !settings.base_url.trim().is_empty() {
        return settings.base_url.trim().to_string();
    }
    "https://api.anthropic.com".to_string()
}

async fn check_anthropic_at_base(settings: &AppSettings, base_url: &str) -> IntegrationCheck {
    let (key, source) = resolve_anthropic_api_key(settings);

    if key.is_empty() {
        return IntegrationCheck {
            id: "anthropic".to_string(),
            name: "Anthropic API".to_string(),
            available: false,
            active_transport: "none".to_string(),
            version: None,
            detail: "No Anthropic API key configured. Add one in Settings → AI Models or set ANTHROPIC_API_KEY.".to_string(),
            binary_path: None,
        };
    }

    let trimmed_base = base_url.trim().trim_end_matches('/');
    let url = if trimmed_base.ends_with("/v1") {
        format!("{}/models", trimmed_base)
    } else {
        format!("{}/v1/models", trimmed_base)
    };

    let client = reqwest::Client::new();
    let resp = match client
        .get(&url)
        .header("x-api-key", &key)
        .header("anthropic-version", "2023-06-01")
        .timeout(Duration::from_secs(8))
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return IntegrationCheck {
                id: "anthropic".to_string(),
                name: "Anthropic API".to_string(),
                available: false,
                active_transport: "none".to_string(),
                version: None,
                detail: format!("Anthropic API live check failed ({}): {}", source, e),
                binary_path: None,
            };
        }
    };

    let status = resp.status();
    if status.is_success() {
        let model_count = resp
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v.get("data").and_then(|d| d.as_array()).map(|a| a.len()));
        let detail = match model_count {
            Some(n) => format!(
                "Anthropic API verified via {} ({} models accessible).",
                source, n
            ),
            None => format!("Anthropic API verified via {}.", source),
        };
        IntegrationCheck {
            id: "anthropic".to_string(),
            name: "Anthropic API".to_string(),
            available: true,
            active_transport: "https".to_string(),
            version: None,
            detail,
            binary_path: None,
        }
    } else {
        let body = resp.text().await.unwrap_or_default();
        let err_hint = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| {
                v.get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| {
                let s = body.trim();
                if s.len() > 160 {
                    format!("{}...", &s[..160])
                } else {
                    s.to_string()
                }
            });
        let detail = if err_hint.is_empty() {
            format!(
                "Anthropic API key ({}) rejected with HTTP {}.",
                source, status
            )
        } else {
            format!(
                "Anthropic API key ({}) failed with HTTP {}: {}",
                source, status, err_hint
            )
        };
        IntegrationCheck {
            id: "anthropic".to_string(),
            name: "Anthropic API".to_string(),
            available: false,
            active_transport: "none".to_string(),
            version: None,
            detail,
            binary_path: None,
        }
    }
}

pub async fn check_anthropic(settings: &AppSettings) -> IntegrationCheck {
    let base = resolve_anthropic_base_url(settings);
    check_anthropic_at_base(settings, &base).await
}

// ============================================================================
// Live Model Discovery (Anthropic API + Claude Code CLI + Pi CLI)
// ============================================================================

const MODELS_CACHE_TTL: Duration = Duration::from_secs(300);

fn models_cache() -> &'static RwLock<Option<(Instant, IntegrationsModelsResponse)>> {
    static CACHE: OnceLock<RwLock<Option<(Instant, IntegrationsModelsResponse)>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(None))
}

fn parse_anthropic_models_payload(payload: &Value) -> Vec<ProviderModelOption> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = payload.get("data").and_then(|d| d.as_array()) {
        for (idx, item) in arr.iter().enumerate() {
            let id = match item.get("id").and_then(|v| v.as_str()) {
                Some(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => continue,
            };
            if !seen.insert(id.clone()) {
                continue;
            }
            let name = item
                .get("display_name")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| id.clone());
            out.push(ProviderModelOption {
                id,
                name,
                provider: "anthropic".to_string(),
                is_default: idx == 0,
            });
        }
    }
    out
}

pub async fn list_anthropic_api_models(settings: &AppSettings) -> ProviderModelsGroup {
    let (key, _source) = resolve_anthropic_api_key(settings);
    if key.is_empty() {
        return ProviderModelsGroup {
            provider: "anthropic".to_string(),
            available: false,
            source: "no_key".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(
                "Add an Anthropic API key in Settings to load Anthropic API models, or use Anthropic (Claude Code)."
                    .to_string(),
            ),
        };
    }

    let base = resolve_anthropic_base_url(settings);
    let trimmed_base = base.trim().trim_end_matches('/');
    let url = if trimmed_base.ends_with("/v1") {
        format!("{}/models?limit=100", trimmed_base)
    } else {
        format!("{}/v1/models?limit=100", trimmed_base)
    };

    let client = reqwest::Client::new();
    match client
        .get(&url)
        .header("x-api-key", &key)
        .header("anthropic-version", "2023-06-01")
        .timeout(Duration::from_secs(10))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
            Ok(payload) => {
                let models = parse_anthropic_models_payload(&payload);
                let current_model_id = models.first().map(|m| m.id.clone());
                ProviderModelsGroup {
                    provider: "anthropic".to_string(),
                    available: true,
                    source: "anthropic_api".to_string(),
                    current_model_id,
                    models,
                    error: None,
                }
            }
            Err(e) => ProviderModelsGroup {
                provider: "anthropic".to_string(),
                available: false,
                source: "anthropic_api".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(format!("Failed to parse Anthropic /v1/models response: {e}")),
            },
        },
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            ProviderModelsGroup {
                provider: "anthropic".to_string(),
                available: false,
                source: "anthropic_api".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(format!(
                    "Anthropic /v1/models returned HTTP {}: {}",
                    status,
                    body.trim().chars().take(160).collect::<String>()
                )),
            }
        }
        Err(e) => ProviderModelsGroup {
            provider: "anthropic".to_string(),
            available: false,
            source: "anthropic_api".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(format!("Anthropic /v1/models request failed: {e}")),
        },
    }
}

pub async fn list_claude_code_models(
    settings: &AppSettings,
    anthropic_api_models: &[ProviderModelOption],
) -> ProviderModelsGroup {
    let check = check_claude_code(settings).await;
    if !check.available {
        return ProviderModelsGroup {
            provider: "claude_code".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(check.detail),
        };
    }

    let mut models = vec![
        ProviderModelOption {
            id: "opus".to_string(),
            name: "Claude Opus (Latest)".to_string(),
            provider: "claude_code".to_string(),
            is_default: false,
        },
        ProviderModelOption {
            id: "sonnet".to_string(),
            name: "Claude Sonnet (Latest)".to_string(),
            provider: "claude_code".to_string(),
            is_default: true,
        },
        ProviderModelOption {
            id: "haiku".to_string(),
            name: "Claude Haiku (Latest)".to_string(),
            provider: "claude_code".to_string(),
            is_default: false,
        },
    ];

    let mut seen: HashSet<String> = models.iter().map(|m| m.id.clone()).collect();
    for m in anthropic_api_models {
        if seen.insert(m.id.clone()) {
            models.push(ProviderModelOption {
                id: m.id.clone(),
                name: m.name.clone(),
                provider: "claude_code".to_string(),
                is_default: false,
            });
        }
    }

    ProviderModelsGroup {
        provider: "claude_code".to_string(),
        available: true,
        source: "claude_cli".to_string(),
        current_model_id: Some("sonnet".to_string()),
        models,
        error: None,
    }
}

struct TempFileGuard(Option<PathBuf>);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn format_pi_model_id(provider: &str, id: &str) -> String {
    let p = provider.trim();
    let m = id.trim();
    if p.is_empty() || m.contains('/') {
        m.to_string()
    } else {
        format!("{p}/{m}")
    }
}

fn extract_pi_message_text(msg: &Value) -> String {
    let mut out = String::new();
    if let Some(content) = msg.get("content") {
        if let Some(s) = content.as_str() {
            out.push_str(s);
        } else if let Some(arr) = content.as_array() {
            for block in arr {
                if block.get("type").and_then(|t| t.as_str()) == Some("text") {
                    if let Some(t) = block.get("text").and_then(|t| t.as_str()) {
                        out.push_str(t);
                    }
                }
            }
        }
    }
    out
}

fn extract_pi_message_error(msg: &Value) -> Option<String> {
    let stop_reason = msg.get("stopReason").and_then(|s| s.as_str()).unwrap_or("");
    if let Some(err_msg) = msg
        .get("errorMessage")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(err_msg.to_string());
    }
    if stop_reason == "error" || stop_reason == "aborted" {
        return Some(format!("Pi assistant stopped with reason: {stop_reason}"));
    }
    None
}

pub async fn list_pi_models(settings: &AppSettings) -> ProviderModelsGroup {
    let Some(bin) = resolve_pi_binary(settings) else {
        return ProviderModelsGroup {
            provider: "pi".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(
                "Pi CLI (`pi`) not found. Install `@earendil-works/pi-coding-agent` or set its path in Settings → AI Models & Integrations."
                    .to_string(),
            ),
        };
    };

    let mut cmd = Command::new(&bin);
    cmd.args([
        "--mode",
        "rpc",
        "--no-session",
        "--no-extensions",
        "--no-skills",
        "--no-prompt-templates",
        "--no-themes",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return ProviderModelsGroup {
                provider: "pi".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(format!("Failed to launch `pi`: {e}")),
            };
        }
    };

    let Some(mut stdin) = child.stdin.take() else {
        let _ = child.kill().await;
        return ProviderModelsGroup {
            provider: "pi".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some("Failed to open `pi` stdin".to_string()),
        };
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        return ProviderModelsGroup {
            provider: "pi".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some("Failed to open `pi` stdout".to_string()),
        };
    };

    let payload = "{\"id\":\"1\",\"type\":\"get_state\"}\n{\"id\":\"2\",\"type\":\"get_available_models\"}\n";
    if let Err(e) = stdin.write_all(payload.as_bytes()).await {
        let _ = child.kill().await;
        return ProviderModelsGroup {
            provider: "pi".to_string(),
            available: false,
            source: "pi_rpc".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(format!("Failed writing to `pi` stdin: {e}")),
        };
    }
    let _ = stdin.flush().await;
    drop(stdin);

    let mut lines = BufReader::new(stdout).lines();
    let mut state_resp: Option<Value> = None;
    let mut models_resp: Option<Value> = None;

    let read_res = tokio::time::timeout(Duration::from_secs(8), async {
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if v.get("type").and_then(|t| t.as_str()) != Some("response") {
                continue;
            }
            match v.get("id").and_then(|id| id.as_str()) {
                Some("1") => state_resp = Some(v),
                Some("2") => models_resp = Some(v),
                _ => {}
            }
            if state_resp.is_some() && models_resp.is_some() {
                break;
            }
        }
    })
    .await;

    let _ = child.kill().await;

    if read_res.is_err() && models_resp.is_none() {
        return ProviderModelsGroup {
            provider: "pi".to_string(),
            available: false,
            source: "pi_rpc".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some("Timed out waiting for `pi --mode rpc` model list (8s)".to_string()),
        };
    }

    let current_model_id = state_resp
        .as_ref()
        .filter(|r| r.get("success").and_then(|b| b.as_bool()) == Some(true))
        .and_then(|r| r.get("data"))
        .and_then(|d| d.get("model"))
        .and_then(|m| {
            let id = m.get("id").and_then(|s| s.as_str())?.trim();
            if id.is_empty() {
                return None;
            }
            let prov = m.get("provider").and_then(|s| s.as_str()).unwrap_or("");
            Some(format_pi_model_id(prov, id))
        });

    let mut models = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = models_resp
        .as_ref()
        .filter(|r| r.get("success").and_then(|b| b.as_bool()) == Some(true))
        .and_then(|r| r.get("data"))
        .and_then(|d| d.get("models"))
        .and_then(|m| m.as_array())
    {
        for item in arr {
            let Some(raw_id) = item.get("id").and_then(|s| s.as_str()).map(str::trim) else {
                continue;
            };
            if raw_id.is_empty() {
                continue;
            }
            let prov = item.get("provider").and_then(|s| s.as_str()).unwrap_or("");
            let full_id = format_pi_model_id(prov, raw_id);
            if !seen.insert(full_id.clone()) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(|s| s.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(raw_id)
                .to_string();
            let is_default = current_model_id.as_deref() == Some(full_id.as_str());
            models.push(ProviderModelOption {
                id: full_id,
                name,
                provider: "pi".to_string(),
                is_default,
            });
        }
    }

    if models.is_empty() {
        return ProviderModelsGroup {
            provider: "pi".to_string(),
            available: false,
            source: "pi_rpc".to_string(),
            current_model_id,
            models,
            error: Some(
                "Pi CLI detected, but no models/providers are authenticated. Run `pi` and use `/login` (or set provider API keys)."
                    .to_string(),
            ),
        };
    }

    ProviderModelsGroup {
        provider: "pi".to_string(),
        available: true,
        source: "pi_rpc".to_string(),
        current_model_id,
        models,
        error: None,
    }
}

pub async fn check_pi(settings: &AppSettings) -> IntegrationCheck {
    let Some(bin) = resolve_pi_binary(settings) else {
        return IntegrationCheck {
            id: "pi".to_string(),
            name: "Pi".to_string(),
            available: false,
            active_transport: "none".to_string(),
            version: None,
            detail: "Pi CLI not found. Install `@earendil-works/pi-coding-agent` (`pi`) or set its path in Settings → AI Models & Integrations."
                .to_string(),
            binary_path: None,
        };
    };

    let (ver_res, models_group) = tokio::join!(run_version_check(&bin), list_pi_models(settings));
    match ver_res {
        Ok(version) => {
            if models_group.available && !models_group.models.is_empty() {
                let mut providers: Vec<String> = Vec::new();
                for m in &models_group.models {
                    if let Some((p, _)) = m.id.split_once('/') {
                        if !p.is_empty() && !providers.iter().any(|x| x == p) {
                            providers.push(p.to_string());
                        }
                    }
                }
                let prov_suffix = if providers.is_empty() {
                    String::new()
                } else {
                    format!(": {}", providers.join(", "))
                };
                IntegrationCheck {
                    id: "pi".to_string(),
                    name: "Pi".to_string(),
                    available: true,
                    active_transport: "rpc".to_string(),
                    version: Some(version.clone()),
                    detail: format!(
                        "Pi CLI ready (v{} · {} models{})",
                        version.trim_start_matches('v'),
                        models_group.models.len(),
                        prov_suffix
                    ),
                    binary_path: Some(bin.to_string_lossy().to_string()),
                }
            } else {
                IntegrationCheck {
                    id: "pi".to_string(),
                    name: "Pi".to_string(),
                    available: false,
                    active_transport: "rpc".to_string(),
                    version: Some(version),
                    detail: models_group.error.unwrap_or_else(|| {
                        "Pi CLI detected, but no providers are logged in. Run `pi` and use `/login`."
                            .to_string()
                    }),
                    binary_path: Some(bin.to_string_lossy().to_string()),
                }
            }
        }
        Err(err) => IntegrationCheck {
            id: "pi".to_string(),
            name: "Pi".to_string(),
            available: false,
            active_transport: "none".to_string(),
            version: None,
            detail: format!("Found binary at {} but version check failed: {}", bin.display(), err),
            binary_path: Some(bin.to_string_lossy().to_string()),
        },
    }
}

pub async fn stream_pi(
    system_prompt: &str,
    prompt: &str,
    model: Option<&str>,
    working_dir: Option<&str>,
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let bin = resolve_pi_binary(settings).ok_or_else(|| {
        "Pi CLI (`pi`) not found. Install `@earendil-works/pi-coding-agent` or configure its path in Settings → AI Models & Integrations."
            .to_string()
    })?;

    validate_explicit_working_dir(working_dir)?;

    let sys_guard = if !system_prompt.trim().is_empty() {
        let tmp_path = std::env::temp_dir()
            .join(format!("clankers-pi-sys-{}.md", uuid::Uuid::new_v4()));
        std::fs::write(&tmp_path, system_prompt)
            .map_err(|e| format!("Failed to write Pi system prompt temp file: {e}"))?;
        TempFileGuard(Some(tmp_path))
    } else {
        TempFileGuard(None)
    };

    let mut cmd = Command::new(&bin);
    cmd.args([
        "--mode",
        "rpc",
        "--no-session",
        "--no-extensions",
        "--no-skills",
        "--no-prompt-templates",
        "--no-themes",
    ]);

    if let Some(ref sys_path) = sys_guard.0 {
        cmd.arg("--append-system-prompt").arg(sys_path);
    }

    if let Some(m) = model.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--model").arg(m);
    }

    let thinking = settings.pi_thinking_level.trim().to_ascii_lowercase();
    if matches!(
        thinking.as_str(),
        "off" | "minimal" | "low" | "medium" | "high" | "xhigh"
    ) {
        cmd.arg("--thinking").arg(thinking);
    }

    if settings.execution_mode == "Off" {
        cmd.arg("--no-tools");
    }

    let cwd = resolve_working_dir(working_dir, &settings.claude_working_dir)
        .or_else(|| env::current_dir().ok())
        .or_else(dirs::home_dir);
    if let Some(dir) = cwd {
        if dir.is_dir() {
            cmd.current_dir(dir);
        }
    }

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn Pi CLI ({}): {e}", bin.display()))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to capture `pi` stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture `pi` stdout".to_string())?;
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

    let prompt_cmd = json!({
        "id": "prompt-1",
        "type": "prompt",
        "message": prompt
    });
    let mut prompt_line =
        serde_json::to_string(&prompt_cmd).map_err(|e| format!("Serialize Pi prompt: {e}"))?;
    prompt_line.push('\n');
    stdin
        .write_all(prompt_line.as_bytes())
        .await
        .map_err(|e| format!("Failed writing prompt to `pi`: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Failed flushing `pi` stdin: {e}"))?;

    let mut lines = BufReader::new(stdout).lines();
    let mut emitted_any = false;
    let mut fallback_text = String::new();
    let mut last_error: Option<String> = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);

    loop {
        let line_opt = tokio::select! {
            res = lines.next_line() => {
                match res {
                    Ok(opt) => opt,
                    Err(e) => {
                        last_error = Some(format!("Pi stdout read error: {e}"));
                        break;
                    }
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                last_error = Some("Timed out waiting for Pi response (300s)".to_string());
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
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        let ev_type = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match ev_type {
            "response" => {
                if v.get("id").and_then(|id| id.as_str()) == Some("prompt-1")
                    && v.get("success").and_then(|b| b.as_bool()) == Some(false)
                {
                    let msg = v
                        .get("error")
                        .and_then(|e| e.as_str())
                        .unwrap_or("Pi prompt rejected");
                    last_error = Some(msg.to_string());
                    break;
                }
            }
            "message_update" => {
                if let Some(ame) = v.get("assistantMessageEvent") {
                    match ame.get("type").and_then(|t| t.as_str()).unwrap_or("") {
                        "text_delta" => {
                            if let Some(delta) = ame.get("delta").and_then(|d| d.as_str()) {
                                if !delta.is_empty() {
                                    emitted_any = true;
                                    if tx.send(Ok(delta.to_string())).await.is_err() {
                                        let _ = child.kill().await;
                                        return Ok(());
                                    }
                                }
                            }
                        }
                        "error" => {
                            let err_msg = ame
                                .get("error")
                                .and_then(|e| e.get("errorMessage"))
                                .and_then(|s| s.as_str())
                                .or_else(|| ame.get("errorMessage").and_then(|s| s.as_str()))
                                .or_else(|| ame.get("reason").and_then(|s| s.as_str()))
                                .unwrap_or("Pi model error");
                            last_error = Some(err_msg.to_string());
                        }
                        _ => {}
                    }
                }
            }
            "auto_retry_end" => {
                if v.get("success").and_then(|b| b.as_bool()) == Some(false) {
                    if let Some(err_msg) = v
                        .get("finalError")
                        .and_then(|s| s.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        last_error = Some(err_msg.to_string());
                    }
                }
            }
            "extension_ui_request" => {
                let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
                if matches!(method, "select" | "confirm" | "input" | "editor") {
                    if let Some(req_id) = v.get("id").and_then(|id| id.as_str()) {
                        let resp = json!({
                            "type": "extension_ui_response",
                            "id": req_id,
                            "cancelled": true
                        });
                        if let Ok(mut s) = serde_json::to_string(&resp) {
                            s.push('\n');
                            let _ = stdin.write_all(s.as_bytes()).await;
                            let _ = stdin.flush().await;
                        }
                    }
                }
            }
            "message_end" => {
                if let Some(msg) = v.get("message") {
                    if msg.get("role").and_then(|r| r.as_str()) == Some("assistant") {
                        if let Some(err) = extract_pi_message_error(msg) {
                            last_error = Some(err);
                        }
                        let txt = extract_pi_message_text(msg);
                        if !txt.trim().is_empty() {
                            fallback_text = txt;
                        }
                    }
                }
            }
            "agent_end" => {
                if let Some(msgs) = v.get("messages").and_then(|m| m.as_array()) {
                    if let Some(last_asst) = msgs
                        .iter()
                        .rev()
                        .find(|m| m.get("role").and_then(|r| r.as_str()) == Some("assistant"))
                    {
                        if let Some(err) = extract_pi_message_error(last_asst) {
                            last_error = Some(err);
                        }
                        if !emitted_any {
                            let txt = extract_pi_message_text(last_asst);
                            if !txt.trim().is_empty() {
                                fallback_text = txt;
                            }
                        }
                    }
                }
                break;
            }
            _ => {}
        }
    }

    drop(stdin);
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    let _ = child.kill().await;
    let stderr_text = stderr_task.await.unwrap_or_default();
    drop(sys_guard);

    if !emitted_any && !fallback_text.trim().is_empty() {
        let _ = tx.send(Ok(fallback_text)).await;
        return Ok(());
    }

    if let Some(err) = last_error {
        if !emitted_any {
            return Err(if stderr_text.trim().is_empty() {
                err
            } else {
                format!("{err} ({})", stderr_text.trim())
            });
        }
    }

    if !emitted_any && !stderr_text.trim().is_empty() {
        return Err(format!("Pi CLI error: {}", stderr_text.trim()));
    }

    Ok(())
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

    let (anthropic, pi) = tokio::join!(
        list_anthropic_api_models(settings),
        list_pi_models(settings),
    );
    let claude_code = list_claude_code_models(settings, &anthropic.models).await;

    let res = IntegrationsModelsResponse {
        anthropic,
        claude_code,
        pi,
        fetched_at: Utc::now().to_rfc3339(),
    };

    let mut guard = models_cache().write().await;
    *guard = Some((Instant::now(), res.clone()));
    res
}

pub async fn check_all_integrations(settings: &AppSettings) -> IntegrationsStatusResponse {
    let (claude_code, anthropic, pi) = tokio::join!(
        check_claude_code(settings),
        check_anthropic(settings),
        check_pi(settings),
    );
    IntegrationsStatusResponse {
        claude_code,
        anthropic,
        pi,
    }
}

pub async fn test_integration(
    settings: &AppSettings,
    integration: &str,
) -> Result<IntegrationCheck, String> {
    match integration.trim() {
        "claude_code" => Ok(check_claude_code(settings).await),
        "anthropic" => Ok(check_anthropic(settings).await),
        "pi" => Ok(check_pi(settings).await),
        other => Err(format!("Unknown integration: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_check_all_integrations_returns_valid_checks() {
        let mut settings = AppSettings::default();
        settings.claude_cli_path = "/nonexistent/path/to/claude".to_string();
        settings.pi_cli_path = "/nonexistent/path/to/pi".to_string();

        let status = check_all_integrations(&settings).await;
        assert_eq!(status.claude_code.id, "claude_code");
        assert_eq!(status.anthropic.id, "anthropic");
        assert_eq!(status.pi.id, "pi");
    }

    #[test]
    fn test_valid_claude_model() {
        assert!(is_valid_claude_model("claude-sonnet-4-6"));
        assert!(is_valid_claude_model("sonnet"));
        assert!(is_valid_claude_model("opus"));
        assert!(is_valid_claude_model("haiku"));
        assert!(is_valid_claude_model("sonnet[1m]"));
        assert!(is_valid_claude_model("us.anthropic.claude-sonnet-4-20250514-v1:0"));
        assert!(is_valid_claude_model("anthropic.claude-3-5-sonnet-20241022-v2:0"));
        assert!(is_valid_claude_model("claude-3-5-sonnet-v2@20241022"));
        assert!(is_valid_claude_model("publishers/anthropic/models/claude-sonnet-4@20250514"));
        assert!(is_valid_claude_model("arn:aws:bedrock:us-east-1:123456789012:inference-profile/my-profile"));
        assert!(!is_valid_claude_model("grok-3-mini"));
        assert!(!is_valid_claude_model(""));
        assert!(!is_valid_claude_model("claude sonnet"));
    }

    #[tokio::test]
    async fn test_check_anthropic_live_http() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            // Handle 2 sequential requests: first returns 200, second returns 401
            for (status_line, body) in [
                (
                    "HTTP/1.1 200 OK",
                    r#"{"data":[{"id":"claude-sonnet-4-6"}]}"#,
                ),
                (
                    "HTTP/1.1 401 Unauthorized",
                    r#"{"error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
                ),
            ] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                assert!(req.contains("get /v1/models"));
                assert!(req.contains("x-api-key:"));
                assert!(req.contains("anthropic-version: 2023-06-01"));

                let resp = format!(
                    "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let mut settings = AppSettings::default();
        settings.provider = "anthropic".to_string();
        settings.api_key = "sk-ant-test-key".to_string();
        let base_url = format!("http://{}", addr);

        let ok_check = check_anthropic_at_base(&settings, &base_url).await;
        assert!(ok_check.available, "expected available, got: {:?}", ok_check);
        assert_eq!(ok_check.active_transport, "https");
        assert!(ok_check.detail.contains("1 models"));

        let bad_check = check_anthropic_at_base(&settings, &base_url).await;
        assert!(!bad_check.available);
        assert_eq!(bad_check.active_transport, "none");
        assert!(bad_check.detail.contains("401"));

        server.await.unwrap();
    }

    #[tokio::test]
    async fn test_claude_code_markers_and_nonzero_exit_error() {
        use std::os::unix::fs::PermissionsExt;

        let script_path = std::env::temp_dir().join(format!(
            "mock-claude-code-{}.py",
            uuid::Uuid::new_v4()
        ));
        let script = r#"#!/usr/bin/env python3
import json, sys

_ = sys.stdin.read()
events = [
    {"type": "stream_event", "event": {"type": "content_block_start", "content_block": {"type": "thinking"}}},
    {"type": "stream_event", "event": {"type": "content_block_start", "content_block": {"type": "tool_use", "name": "Read"}}},
    {"type": "stream_event", "event": {"delta": {"text": "Partial output"}}}
]
for ev in events:
    sys.stdout.write(json.dumps(ev) + "\n")
    sys.stdout.flush()
sys.stderr.write("fatal claude error\n")
sys.stderr.flush()
sys.exit(1)
"#;
        std::fs::write(&script_path, script).unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let mut settings = AppSettings::default();
        settings.claude_cli_path = script_path.to_string_lossy().to_string();

        // Nonexistent working_dir should fail before spawning
        let (tx0, _rx0) = mpsc::channel(8);
        let dir_err = stream_claude_code(
            "",
            "hi",
            None,
            Some("/nonexistent/working/dir/clankers"),
            &settings,
            &tx0,
        )
        .await
        .unwrap_err();
        assert!(dir_err.contains("Working directory does not exist"));

        // Non-zero exit must return Err even after emitting text & markers
        let (tx, mut rx) = mpsc::channel(16);
        let err = stream_claude_code("", "hi", Some("us.anthropic.claude-sonnet-4-20250514-v1:0"), None, &settings, &tx)
            .await
            .unwrap_err();
        drop(tx);
        assert!(err.contains("fatal claude error"));

        let mut chunks = String::new();
        while let Some(c) = rx.recv().await {
            chunks.push_str(&c.unwrap());
        }
        assert!(chunks.contains("_[Thinking...]_"));
        assert!(chunks.contains("_[Using tool: Read]_"));
        assert!(chunks.contains("Partial output"));

        let _ = std::fs::remove_file(&script_path);
    }

    #[test]
    fn test_parse_anthropic_models_payload() {
        let payload = json!({
            "data": [
                { "id": "claude-opus-5-5-20260901", "display_name": "Claude Opus 5.5" },
                { "id": "claude-sonnet-5-5-20260901", "display_name": "Claude Sonnet 5.5" }
            ]
        });
        let models = parse_anthropic_models_payload(&payload);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "claude-opus-5-5-20260901");
        assert_eq!(models[0].name, "Claude Opus 5.5");
        assert!(models[0].is_default);
        assert_eq!(models[1].id, "claude-sonnet-5-5-20260901");
        assert!(!models[1].is_default);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_pi_rpc_check_models_and_stream() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("clankers-pi-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let script_path = dir.join("fake-pi");
        let log_path = dir.join("args.json");

        let script = format!(
            r#"#!/usr/bin/env python3
import sys, json, os

args = sys.argv[1:]
if "--version" in args:
    print("0.78.0-mock")
    sys.exit(0)

sys_content = ""
if "--append-system-prompt" in args:
    idx = args.index("--append-system-prompt")
    p = args[idx + 1]
    if os.path.isfile(p):
        with open(p, "r") as f:
            sys_content = f.read()

with open({log_path:?}, "w") as lf:
    json.dump({{"args": args, "sys": sys_content}}, lf)

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    t = msg.get("type")
    mid = msg.get("id")
    if t == "get_state":
        send({{
            "id": mid,
            "type": "response",
            "command": "get_state",
            "success": True,
            "data": {{
                "model": {{"id": "gpt-5.4", "name": "GPT-5.4", "provider": "openai-codex"}}
            }}
        }})
    elif t == "get_available_models":
        send({{
            "id": mid,
            "type": "response",
            "command": "get_available_models",
            "success": True,
            "data": {{
                "models": [
                    {{"id": "gpt-5.4", "name": "GPT-5.4", "provider": "openai-codex"}},
                    {{"id": "gemini-4-neon", "name": "Gemini 4 Neon", "provider": "google"}}
                ]
            }}
        }})
    elif t == "prompt":
        text = msg.get("message", "")
        if "FAIL_PROMPT" in text:
            send({{"id": mid, "type": "response", "command": "prompt", "success": False, "error": "Auth expired"}})
            break
        send({{"id": mid, "type": "response", "command": "prompt", "success": True}})
        # Test extension_ui_request cancellation handling
        send({{"type": "extension_ui_request", "id": "ui-1", "method": "confirm", "title": "Confirm?"}})
        ui_resp = json.loads(sys.stdin.readline())
        assert ui_resp.get("cancelled") is True
        send({{"type": "agent_start"}})
        send({{"type": "message_update", "message": {{}}, "assistantMessageEvent": {{"type": "text_delta", "delta": "Hello from "}}}})
        send({{"type": "message_update", "message": {{}}, "assistantMessageEvent": {{"type": "text_delta", "delta": "Pi RPC!"}}}})
        send({{"type": "agent_end", "messages": [{{"role": "assistant", "content": [{{"type": "text", "text": "Hello from Pi RPC!"}}]}}]}})
        break
"#,
            log_path = log_path.to_string_lossy().to_string()
        );

        std::fs::write(&script_path, script).unwrap();
        let mut perms = std::fs::metadata(&script_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script_path, perms).unwrap();

        let mut settings = AppSettings::default();
        settings.pi_cli_path = script_path.to_string_lossy().to_string();
        settings.pi_thinking_level = "high".to_string();
        settings.execution_mode = "Off".to_string();

        // 1. check_pi & list_pi_models
        let check = check_pi(&settings).await;
        assert!(check.available, "expected pi check available: {:?}", check);
        assert_eq!(check.active_transport, "rpc");
        assert_eq!(check.version.as_deref(), Some("0.78.0-mock"));

        let group = list_pi_models(&settings).await;
        assert!(group.available);
        assert_eq!(group.current_model_id.as_deref(), Some("openai-codex/gpt-5.4"));
        assert_eq!(group.models.len(), 2);
        assert_eq!(group.models[0].id, "openai-codex/gpt-5.4");
        assert!(group.models[0].is_default);
        assert_eq!(group.models[1].id, "google/gemini-4-neon");

        // 2. stream_pi success + flags + temp sys prompt
        let (tx, mut rx) = mpsc::channel(16);
        stream_pi(
            "You are Batu Khan.",
            "Say hi",
            Some("google/gemini-4-neon"),
            None,
            &settings,
            &tx,
        )
        .await
        .expect("stream_pi should succeed");
        drop(tx);

        let mut collected = String::new();
        while let Some(item) = rx.recv().await {
            collected.push_str(&item.unwrap());
        }
        assert_eq!(collected, "Hello from Pi RPC!");

        let logged: Value = serde_json::from_str(&std::fs::read_to_string(&log_path).unwrap()).unwrap();
        let logged_args: Vec<String> = logged["args"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        assert!(logged_args.contains(&"--model".to_string()));
        assert!(logged_args.contains(&"google/gemini-4-neon".to_string()));
        assert!(logged_args.contains(&"--thinking".to_string()));
        assert!(logged_args.contains(&"high".to_string()));
        assert!(logged_args.contains(&"--no-tools".to_string()));
        assert_eq!(logged["sys"].as_str(), Some("You are Batu Khan."));

        // 3. stream_pi rejected prompt error
        let (tx2, _rx2) = mpsc::channel(8);
        let err = stream_pi("", "FAIL_PROMPT", None, None, &settings, &tx2)
            .await
            .expect_err("expected prompt rejection error");
        assert!(err.contains("Auth expired"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
