use crate::models::{
    AntigravityQuotaBucket, AntigravityQuotaGroup, AntigravityUsageResponse, AppSettings,
    IntegrationCheck, IntegrationsModelsResponse, IntegrationsStatusResponse, ProviderModelOption,
    ProviderModelsGroup,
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
/// Used for 1:1 bot DMs, orchestrated multi-bot threads, side threads, decision sub-chats,
/// message regeneration, summarization, and scheduled routines — matching Claude Code parity.
pub async fn stream_antigravity_acp(
    system_prompt: &str,
    user_prompt: &str,
    model_override: Option<&str>,
    working_dir: Option<&str>,
    extra_dirs: &[String],
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let Some(bin) = resolve_antigravity_cli(settings) else {
        return Err(
            "Antigravity CLI (`agy`) not found. Install Antigravity CLI and run `agy acp --login`."
                .to_string(),
        );
    };

    validate_explicit_working_dir(working_dir)?;

    let cwd = if let Some(explicit) = working_dir.map(str::trim).filter(|s| !s.is_empty()) {
        PathBuf::from(explicit)
    } else if !settings.antigravity_working_dir.trim().is_empty()
        && Path::new(settings.antigravity_working_dir.trim()).is_dir()
    {
        PathBuf::from(settings.antigravity_working_dir.trim())
    } else {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
    };
    let cwd_str = cwd.to_string_lossy().to_string();

    let perm_mode =
        crate::models::normalize_antigravity_permission_mode(&settings.antigravity_permission_mode);

    let mut cmd = Command::new(&bin);
    cmd.arg("acp");
    if perm_mode == "bypass" && settings.execution_mode != "Off" {
        cmd.arg("--dangerously-skip-permissions");
    }
    let mut added_dirs: HashSet<PathBuf> = HashSet::new();
    added_dirs.insert(cwd.clone());
    for extra in extra_dirs {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if p.is_dir() && added_dirs.insert(p.clone()) {
            cmd.arg("--add-dir").arg(trimmed);
        }
    }
    cmd.current_dir(&cwd)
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

    let supports_sys_append = init_resp
        .pointer("/result/agentCapabilities/_meta/antigravity/systemPrompt/append")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let sys_trimmed = system_prompt.trim();

    // 2. session/new (with native systemPrompt.append when advertised by agy acp)
    let mut session_params = json!({
        "cwd": cwd_str,
        "mcpServers": []
    });
    if supports_sys_append && !sys_trimmed.is_empty() {
        session_params["_meta"] = json!({
            "antigravity": {
                "systemPrompt": {
                    "append": sys_trimmed
                }
            }
        });
    }
    send_acp_jsonrpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": session_params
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

    // 2b. Best-effort session/set_mode (mirrors Claude Code --permission-mode)
    let mut next_rpc_id: u64 = 3;
    if matches!(perm_mode.as_str(), "accept-edits" | "auto" | "plan") {
        let set_mode_id = next_rpc_id;
        next_rpc_id += 1;
        if send_acp_jsonrpc(
            &mut stdin,
            &json!({
                "jsonrpc": "2.0",
                "id": set_mode_id,
                "method": "session/set_mode",
                "params": {
                    "sessionId": session_id,
                    "modeId": perm_mode
                }
            }),
        )
        .await
        .is_ok()
        {
            let _ = read_acp_response(&mut lines, set_mode_id, Duration::from_secs(5)).await;
        }
    }

    // 2c. Best-effort session/set_model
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
    let combined_prompt = if supports_sys_append || sys_trimmed.is_empty() {
        user_prompt.trim().to_string()
    } else {
        format!("{}\n\n{}", sys_trimmed, user_prompt.trim())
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

    let mut prompt_err: Option<String> = None;
    let mut in_thinking_block = false;
    let mut seen_tool_calls: HashSet<String> = HashSet::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(STREAM_TIMEOUT_SECS);

    loop {
        let line_opt = tokio::select! {
            _ = tx.closed() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Ok(());
            }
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
                prompt_err = Some(format!(
                    "Timed out waiting for Antigravity ACP response ({STREAM_TIMEOUT_SECS}s)"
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
                match kind {
                    "agent_message_chunk" => {
                        in_thinking_block = false;
                        if let Some(content) = update.get("content") {
                            for text in extract_acp_chunk_texts(content) {
                                if tx.send(Ok(text)).await.is_err() {
                                    let _ = child.kill().await;
                                    let _ = child.wait().await;
                                    return Ok(());
                                }
                            }
                        }
                    }
                    "agent_thought_chunk" => {
                        if !in_thinking_block {
                            in_thinking_block = true;
                            if tx.send(Ok("\n_[Thinking...]_\n".to_string())).await.is_err() {
                                let _ = child.kill().await;
                                let _ = child.wait().await;
                                return Ok(());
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
                            if tx
                                .send(Ok(format!("\n_[Using tool: {}]_\n", title)))
                                .await
                                .is_err()
                            {
                                let _ = child.kill().await;
                                let _ = child.wait().await;
                                return Ok(());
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
    if let Some(st) = status {
        if !st.success() {
            let detail = stderr_text.trim();
            if !detail.is_empty() {
                return Err(format!("Antigravity ACP failed: {detail}"));
            }
            return Err(format!("Antigravity ACP exited with status {st}"));
        }
    }
    Ok(())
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
        .kill_on_drop(true)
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

    let antigravity = list_antigravity_acp_models(settings).await;

    let res = IntegrationsModelsResponse {
        antigravity,
        fetched_at: Utc::now().to_rfc3339(),
    };

    let mut guard = models_cache().write().await;
    *guard = Some((Instant::now(), res.clone()));
    res
}

pub async fn check_all_integrations(settings: &AppSettings) -> IntegrationsStatusResponse {
    IntegrationsStatusResponse {
        antigravity: check_antigravity(settings).await,
    }
}

pub async fn test_integration(
    settings: &AppSettings,
    integration: &str,
) -> Result<IntegrationCheck, String> {
    match integration.trim() {
        "antigravity" | "agy" | "acp" => Ok(check_antigravity(settings).await),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_check_all_integrations_returns_valid_checks() {
        let mut settings = AppSettings::default();
        settings.antigravity_cli_path = "/nonexistent/path/to/agy".to_string();

        let status = check_all_integrations(&settings).await;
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
        stream_antigravity_acp("System prompt", "Hi bot", Some("gemini-4-neon-high"), None, &[], &settings, &tx)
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

        let mut settings = AppSettings::default();
        settings.antigravity_cli_path = script_path.to_string_lossy().to_string();
        settings.antigravity_permission_mode = "accept-edits".to_string();

        // Explicit nonexistent working dir must fail fast before spawning
        let (tx0, _rx0) = mpsc::channel(4);
        let dir_err = stream_antigravity_acp(
            "Sys",
            "Hi",
            None,
            Some("/nonexistent/working/dir/clankers-agy"),
            &[],
            &settings,
            &tx0,
        )
        .await
        .unwrap_err();
        assert!(dir_err.contains("Working directory does not exist"));

        // Native systemPrompt.append + session/set_mode + --add-dir + thinking/tool markers
        let (tx, mut rx) = mpsc::channel(16);
        let extra = vec![ws2.to_string_lossy().to_string()];
        stream_antigravity_acp(
            "You are Builder.",
            "Implement feature X",
            None,
            Some(&ws1.to_string_lossy()),
            &extra,
            &settings,
            &tx,
        )
        .await
        .expect("parity stream_antigravity_acp should succeed");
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
        stream_antigravity_acp(
            "You are Builder.",
            "Quick check",
            None,
            Some(&ws1.to_string_lossy()),
            &[],
            &settings,
            &tx2,
        )
        .await
        .expect("bypass stream_antigravity_acp should succeed");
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

        let mut settings = AppSettings::default();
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
}
