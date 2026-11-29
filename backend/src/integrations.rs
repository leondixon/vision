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
        .map(|s| s.to_string())
        .or_else(|| None);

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

fn effective_antigravity_service(settings: &AppSettings) -> Option<(String, String)> {
    let addr = if !settings.antigravity_address.trim().is_empty() {
        settings.antigravity_address.trim().to_string()
    } else {
        env::var("ANTIGRAVITY_LS_ADDRESS").unwrap_or_default().trim().to_string()
    };
    let token = if !settings.antigravity_token.trim().is_empty() {
        settings.antigravity_token.trim().to_string()
    } else {
        env::var("ANTIGRAVITY_CSRF_TOKEN").unwrap_or_default().trim().to_string()
    };
    if addr.is_empty() || token.is_empty() {
        None
    } else {
        Some((addr, token))
    }
}

fn format_service_base_url(addr: &str) -> String {
    let trimmed = addr.trim().trim_end_matches('/');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{}", trimmed)
    }
}

async fn check_antigravity_service(settings: &AppSettings) -> Result<IntegrationCheck, String> {
    let Some((addr, token)) = effective_antigravity_service(settings) else {
        return Err("Antigravity ConversationService address/token not configured.".to_string());
    };
    let base = format_service_base_url(&addr);
    let url = format!("{}/product.v1.ConversationService/ListConversations", base);
    let client = reqwest::Client::new();
    let resp = client
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("x-antigravity-csrf-token", &token)
        .json(&json!({ "pageSize": 1, "includeArchived": false }))
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map_err(|e| format!("ConversationService unreachable at {addr}: {e}"))?;

    if resp.status().is_success() {
        Ok(IntegrationCheck {
            id: "antigravity".to_string(),
            name: "Antigravity".to_string(),
            available: true,
            active_transport: "conversation_service".to_string(),
            version: None,
            detail: format!("Connected to Antigravity ConversationService at {}", addr),
            binary_path: None,
        })
    } else {
        Err(format!("ConversationService returned HTTP {}", resp.status()))
    }
}

async fn check_antigravity_cli(settings: &AppSettings) -> Result<IntegrationCheck, String> {
    let Some(bin) = resolve_antigravity_cli(settings) else {
        return Err("Antigravity CLI (`agy`) not found in PATH.".to_string());
    };
    let version = run_version_check(&bin).await?;
    Ok(IntegrationCheck {
        id: "antigravity".to_string(),
        name: "Antigravity".to_string(),
        available: true,
        active_transport: "cli".to_string(),
        version: Some(version.clone()),
        detail: format!("Antigravity CLI ready ({})", version),
        binary_path: Some(bin.to_string_lossy().to_string()),
    })
}

async fn check_antigravity_sdk() -> Result<IntegrationCheck, String> {
    let mut cmd = Command::new("python3");
    cmd.args(["-c", "import google.antigravity; print(getattr(google.antigravity, '__version__', 'installed'))"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let out = tokio::time::timeout(Duration::from_secs(4), cmd.output())
        .await
        .map_err(|_| "Timed out checking Python Antigravity SDK".to_string())?
        .map_err(|e| format!("Failed to invoke python3: {e}"))?;

    if out.status.success() {
        let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(IntegrationCheck {
            id: "antigravity".to_string(),
            name: "Antigravity".to_string(),
            available: true,
            active_transport: "sdk".to_string(),
            version: if ver.is_empty() { None } else { Some(ver.clone()) },
            detail: format!("Antigravity Python SDK available ({})", if ver.is_empty() { "installed" } else { &ver }),
            binary_path: find_in_path("python3").map(|p| p.to_string_lossy().to_string()),
        })
    } else {
        Err("Python `google.antigravity` SDK not installed.".to_string())
    }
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
    let matched = arr
        .iter()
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
        })?
        .to_string();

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

/// Streams a single-turn response from Antigravity via `agy acp` (JSON-RPC 2.0 over stdio).
/// Used for 1:1 bot DMs, message regeneration, thread kickoffs, summarization, and routines.
pub async fn stream_antigravity_acp(
    system_prompt: &str,
    user_prompt: &str,
    model_override: Option<&str>,
    working_dir: Option<&str>,
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let Some(bin) = resolve_antigravity_cli(settings) else {
        return Err(
            "Antigravity CLI (`agy`) not found. Install Antigravity CLI and run `agy acp --login`."
                .to_string(),
        );
    };

    let cwd = if let Some(explicit) = working_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(explicit);
        if !p.is_dir() {
            return Err(format!("Working directory does not exist: {}", p.display()));
        }
        p
    } else if !settings.claude_working_dir.trim().is_empty()
        && Path::new(settings.claude_working_dir.trim()).is_dir()
    {
        PathBuf::from(settings.claude_working_dir.trim())
    } else {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    };
    let cwd_str = cwd.to_string_lossy().to_string();

    let mut cmd = Command::new(&bin);
    cmd.arg("acp")
        .current_dir(&cwd)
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
        .ok_or_else(|| "Failed to capture `agy acp` stdin".to_string())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture `agy acp` stdout".to_string())?;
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

    let mut lines = BufReader::new(stdout).lines();

    // 1. initialize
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

    let init_resp = read_acp_response(&mut lines, 1, Duration::from_secs(15)).await?;
    if let Some(err) = init_resp.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("ACP initialize failed");
        let _ = child.kill().await;
        return Err(format!("ACP initialize failed: {msg}"));
    }

    // 2. session/new
    send_acp_jsonrpc(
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

    let session_resp = read_acp_response(&mut lines, 2, Duration::from_secs(15)).await?;
    if let Some(err) = session_resp.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("ACP session/new failed");
        let _ = child.kill().await;
        return Err(format!(
            "ACP session/new failed: {msg}. Ensure you are signed in via `agy acp --login`."
        ));
    }

    let session_id = session_resp
        .get("result")
        .and_then(|r| r.get("sessionId"))
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "ACP session/new did not return a sessionId".to_string())?
        .to_string();

    // 2b. Best-effort session/set_model
    let mut next_rpc_id: u64 = 3;
    let desired_model = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(settings.antigravity_model.trim());
    if let Some(model_id) = match_acp_available_model(&session_resp, desired_model) {
        let set_model_id = next_rpc_id;
        next_rpc_id += 1;
        if send_acp_jsonrpc(
            &mut stdin,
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
            let _ = read_acp_response(&mut lines, set_model_id, Duration::from_secs(5)).await;
        }
    }

    // 3. session/prompt
    let combined_prompt = if system_prompt.trim().is_empty() {
        user_prompt.trim().to_string()
    } else {
        format!("{}\n\n{}", system_prompt.trim(), user_prompt.trim())
    };
    let prompt_rpc_id = next_rpc_id;
    send_acp_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": combined_prompt }]
            }
        }),
    )
    .await?;

    let mut emitted_any = false;
    let mut prompt_err: Option<String> = None;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(300);

    loop {
        let line_opt = tokio::select! {
            res = lines.next_line() => {
                match res {
                    Ok(opt) => opt,
                    Err(e) => {
                        prompt_err = Some(format!("ACP stdout read error: {e}"));
                        break;
                    }
                }
            }
            _ = tokio::time::sleep_until(deadline) => {
                prompt_err = Some("Timed out waiting for Antigravity ACP response".to_string());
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

        if jsonrpc_id_matches(&v, prompt_rpc_id) && v.get("method").is_none() {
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
            if let Some(update) = v.get("params").and_then(|p| p.get("update")) {
                let kind = update
                    .get("sessionUpdate")
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                if kind == "agent_message_chunk" {
                    if let Some(content) = update.get("content") {
                        for text in extract_acp_chunk_texts(content) {
                            emitted_any = true;
                            if tx.send(Ok(text)).await.is_err() {
                                let _ = child.kill().await;
                                return Ok(());
                            }
                        }
                    }
                }
            }
            continue;
        }

        // Agent-initiated JSON-RPC request
        if let Some(rpc_req_id) = v.get("id") {
            if !method.is_empty() {
                if method == "session/request_permission" {
                    let outcome_val = if settings.execution_mode == "Off" {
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
                        &mut stdin,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": rpc_req_id,
                            "result": { "outcome": outcome_val }
                        }),
                    )
                    .await;
                } else {
                    let _ = send_acp_jsonrpc(
                        &mut stdin,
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

    drop(stdin);
    let status = tokio::time::timeout(Duration::from_secs(2), child.wait())
        .await
        .ok()
        .and_then(|r| r.ok());
    let _ = child.kill().await;
    let stderr_text = stderr_task.await.unwrap_or_default();

    if let Some(err) = prompt_err {
        return Err(err);
    }
    if !emitted_any {
        if let Some(st) = status {
            if !st.success() {
                let detail = stderr_text.trim();
                if !detail.is_empty() {
                    return Err(format!("Antigravity ACP failed: {detail}"));
                }
                return Err(format!("Antigravity ACP exited with status {st}"));
            }
        }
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

pub async fn list_antigravity_acp_models(settings: &AppSettings) -> ProviderModelsGroup {
    let bin = match resolve_antigravity_cli(settings) {
        Some(b) => b,
        None => {
            return ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(
                    "Antigravity CLI (`agy`) not found in PATH. Install `agy` to pull live ACP models."
                        .to_string(),
                ),
            };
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
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(format!("Failed to launch `agy acp`: {e}")),
            };
        }
    };

    let mut stdin = match child.stdin.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            return ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some("Failed to open `agy acp` stdin".to_string()),
            };
        }
    };
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill().await;
            return ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some("Failed to open `agy acp` stdout".to_string()),
            };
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
        return ProviderModelsGroup {
            provider: "antigravity".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(format!("ACP initialize write failed: {e}")),
        };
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
            return ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(format!("ACP initialize failed: {msg}")),
            };
        }
        Err(e) => {
            let _ = child.kill().await;
            return ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: false,
                source: "unavailable".to_string(),
                current_model_id: None,
                models: vec![],
                error: Some(e),
            };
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
        return ProviderModelsGroup {
            provider: "antigravity".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(format!("ACP session/new write failed: {e}")),
        };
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
                return ProviderModelsGroup {
                    provider: "antigravity".to_string(),
                    available: false,
                    source: "unavailable".to_string(),
                    current_model_id: None,
                    models: vec![],
                    error: Some(format!(
                        "ACP session/new failed: {msg}. Ensure you are signed in via `agy acp --login`."
                    )),
                };
            }
            let (current_model_id, models) = parse_acp_models_from_session_result(&resp);
            ProviderModelsGroup {
                provider: "antigravity".to_string(),
                available: true,
                source: "acp".to_string(),
                current_model_id,
                models,
                error: None,
            }
        }
        Err(e) => ProviderModelsGroup {
            provider: "antigravity".to_string(),
            available: false,
            source: "unavailable".to_string(),
            current_model_id: None,
            models: vec![],
            error: Some(e),
        },
    }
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

    let (antigravity, anthropic) = tokio::join!(
        list_antigravity_acp_models(settings),
        list_anthropic_api_models(settings),
    );
    let claude_code = list_claude_code_models(settings, &anthropic.models).await;

    let res = IntegrationsModelsResponse {
        antigravity,
        anthropic,
        claude_code,
        fetched_at: Utc::now().to_rfc3339(),
    };

    let mut guard = models_cache().write().await;
    *guard = Some((Instant::now(), res.clone()));
    res
}

pub async fn check_all_integrations(settings: &AppSettings) -> IntegrationsStatusResponse {
    let (claude_code, anthropic, antigravity) = tokio::join!(
        check_claude_code(settings),
        check_anthropic(settings),
        check_antigravity(settings),
    );
    IntegrationsStatusResponse {
        claude_code,
        anthropic,
        antigravity,
    }
}

pub async fn test_integration(
    settings: &AppSettings,
    integration: &str,
) -> Result<IntegrationCheck, String> {
    match integration.trim() {
        "claude_code" => Ok(check_claude_code(settings).await),
        "antigravity" => Ok(check_antigravity(settings).await),
        "anthropic" => Ok(check_anthropic(settings).await),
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
        settings.antigravity_mode = "acp".to_string();
        settings.antigravity_cli_path = "/nonexistent/path/to/agy".to_string();

        let status = check_all_integrations(&settings).await;
        assert_eq!(status.claude_code.id, "claude_code");
        assert_eq!(status.anthropic.id, "anthropic");
        assert_eq!(status.antigravity.id, "antigravity");
        if status.antigravity.available {
            assert_eq!(status.antigravity.active_transport, "acp");
        } else {
            assert_eq!(status.antigravity.active_transport, "none");
        }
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

        let mut settings = AppSettings::default();
        settings.antigravity_cli_path = script_path.to_string_lossy().to_string();
        settings.antigravity_model = "gemini-4-neon-high".to_string();

        let (tx, mut rx) = mpsc::channel(16);
        stream_antigravity_acp("System prompt", "Hi bot", Some("gemini-4-neon-high"), None, &settings, &tx)
            .await
            .expect("stream_antigravity_acp should succeed");
        drop(tx);

        let mut collected = String::new();
        while let Some(item) = rx.recv().await {
            collected.push_str(&item.unwrap());
        }
        assert_eq!(collected, "Hello from ACP (gemini-4-neon-high, selected)");

        let _ = std::fs::remove_file(&script_path);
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

        let mut settings = AppSettings::default();
        settings.antigravity_mode = "acp".to_string();
        settings.antigravity_cli_path = script_path.to_string_lossy().to_string();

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
}
