#![allow(dead_code)]

use crate::models::{
    AppSettings, Bot, RexBlockInfo, RexCaptureResponse, RexProgramStatus, RexSkillSetupResponse,
    RexStatusResponse, RexThreadState, Thread,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const MACOS_APP_REX_CLI: &str =
    "/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(trimmed)
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolve the Rex CLI binary path in priority order:
/// 1. Non-empty `settings.rex_cli_path`
/// 2. `rex` in `PATH`
/// 3. `/Applications/Rex.app/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex`
/// 4. `/opt/homebrew/bin/rex`
/// 5. `/usr/local/bin/rex`
/// 6. `~/.local/bin/rex`
pub fn resolve_rex_cli(settings: &AppSettings) -> Option<PathBuf> {
    let configured = settings.rex_cli_path.trim();
    if !configured.is_empty() {
        let expanded = expand_tilde(configured);
        if expanded.is_file() {
            return Some(expanded);
        }
        if !configured.contains('/') && !configured.contains('\\') {
            if let Some(found) = find_in_path(configured) {
                return Some(found);
            }
        }
    }

    if let Some(found) = find_in_path("rex") {
        return Some(found);
    }

    let mut candidates = vec![
        PathBuf::from(MACOS_APP_REX_CLI),
        PathBuf::from("/opt/homebrew/bin/rex"),
        PathBuf::from("/usr/local/bin/rex"),
    ];
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local/bin/rex"));
    }

    candidates.into_iter().find(|p| p.is_file())
}

fn sanitize_slug(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

pub fn thread_session_label(thread: &Thread) -> String {
    if let Some(existing) = thread.rex_session_label.as_deref() {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let slug = sanitize_slug(&thread.slug);
    if !slug.is_empty() {
        format!("clankers-{slug}")
    } else {
        let fallback = sanitize_slug(&thread.id);
        format!("clankers-{}", if fallback.is_empty() { "thread" } else { &fallback })
    }
}

pub fn bot_block_label(bot: &Bot) -> String {
    let slug = sanitize_slug(&bot.name);
    if !slug.is_empty() {
        slug
    } else {
        let fallback = sanitize_slug(&bot.id);
        if fallback.is_empty() {
            "bot".to_string()
        } else {
            fallback
        }
    }
}

fn build_rex_command(cli: &Path, settings: &AppSettings) -> Command {
    let mut cmd = Command::new(cli);
    let server = settings.rex_server.trim();
    if !server.is_empty() {
        cmd.arg("-S").arg(server);
    }
    cmd
}

async fn run_rex_args(
    cli: &Path,
    settings: &AppSettings,
    args: &[&str],
) -> Result<std::process::Output, String> {
    build_rex_command(cli, settings)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute rex: {e}"))
}

pub(crate) fn parse_rex_version(output: &str) -> (Option<String>, Option<i64>) {
    let mut version = None;
    let mut api_revision = None;
    for line in output.lines() {
        let trimmed = line.trim();
        if version.is_none() && !trimmed.is_empty() {
            version = Some(trimmed.to_string());
        }
        if let Some(rest) = trimmed.strip_prefix("api:") {
            if let Some(idx) = rest.find("revision") {
                let after = rest[idx + "revision".len()..].trim();
                let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(rev) = digits.parse::<i64>() {
                    api_revision = Some(rev);
                }
            }
        }
    }
    (version, api_revision)
}

pub(crate) fn parse_program_status_json(val: &Value) -> RexProgramStatus {
    let record = if let Some(arr) = val.get("records").and_then(|v| v.as_array()) {
        // Prefer the most recent record (last element in Rex's records list), or the first blocked/working one
        arr.iter()
            .rev()
            .find(|r| {
                matches!(
                    r.get("state").and_then(|s| s.as_str()),
                    Some("blocked" | "working" | "error")
                )
            })
            .or_else(|| arr.last())
    } else if val.get("state").is_some() {
        Some(val)
    } else if let Some(inner) = val.get("status").filter(|v| v.is_object()) {
        Some(inner)
    } else {
        None
    };

    let Some(rec) = record else {
        return RexProgramStatus::default();
    };

    let state = rec
        .get("state")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "idle".to_string());

    let app = rec
        .get("effective_app")
        .and_then(|v| v.as_str())
        .or_else(|| rec.get("app").and_then(|v| v.as_str()))
        .map(|s| s.to_string());

    RexProgramStatus {
        state,
        kind: rec.get("kind").and_then(|v| v.as_str()).map(|s| s.to_string()),
        title: rec.get("title").and_then(|v| v.as_str()).map(|s| s.to_string()),
        msg: rec.get("msg").and_then(|v| v.as_str()).map(|s| s.to_string()),
        app,
        progress: rec.get("progress").and_then(|v| v.as_i64()),
        updated_at: rec
            .get("updated_at")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    }
}

pub(crate) fn parse_ports_json(val: &Value) -> Vec<u16> {
    let mut set = BTreeSet::new();
    let collect_item = |item: &Value, set: &mut BTreeSet<u16>| {
        if let Some(n) = item.as_u64() {
            if let Ok(p) = u16::try_from(n) {
                if p > 0 {
                    set.insert(p);
                }
            }
        } else if let Some(obj) = item.as_object() {
            for key in ["port", "local_port", "listen_port"] {
                if let Some(n) = obj.get(key).and_then(|v| v.as_u64()) {
                    if let Ok(p) = u16::try_from(n) {
                        if p > 0 {
                            set.insert(p);
                        }
                    }
                }
            }
        }
    };

    if let Some(arr) = val.get("ports").and_then(|v| v.as_array()) {
        for item in arr {
            collect_item(item, &mut set);
        }
    }
    if let Some(arr) = val.get("records").and_then(|v| v.as_array()) {
        for item in arr {
            collect_item(item, &mut set);
        }
    }
    if let Some(arr) = val.as_array() {
        for item in arr {
            collect_item(item, &mut set);
        }
    }

    set.into_iter().collect()
}

fn find_scripts_dir() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
        }
    }
    for root in roots {
        for ancestor in root.ancestors().take(6) {
            let candidate = ancestor.join("scripts");
            if candidate.join("clankers-rex-msg").is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn build_block_path_env(cli: &Path, existing_path: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(cli_dir) = cli.parent().and_then(|p| p.to_str()) {
        if !cli_dir.is_empty() {
            parts.push(cli_dir.to_string());
        }
    }
    if let Some(scripts_dir) = find_scripts_dir().and_then(|p| p.to_str().map(|s| s.to_string())) {
        if !parts.iter().any(|p| p == &scripts_dir) {
            parts.push(scripts_dir);
        }
    }
    let base = existing_path
        .map(|s| s.to_string())
        .or_else(|| std::env::var("PATH").ok())
        .unwrap_or_else(|| "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin".to_string());
    for seg in base.split(':') {
        if !seg.is_empty() && !parts.iter().any(|p| p == seg) {
            parts.push(seg.to_string());
        }
    }
    parts.join(":")
}

pub(crate) fn expand_bot_command(command: &str) -> (bool, Vec<String>) {
    let trimmed = command.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "" | "claude" => (false, vec!["claude".to_string()]),
        "agy" => (false, vec!["agy".to_string()]),
        "zsh" | "shell" => (true, vec!["zsh".to_string()]),
        _ => {
            let has_shell_meta = trimmed.chars().any(|c| {
                matches!(c, '|' | '&' | ';' | '<' | '>' | '(' | ')' | '$' | '\'' | '"' | '`')
            });
            if has_shell_meta {
                (false, vec!["sh".to_string(), "-c".to_string(), trimmed.to_string()])
            } else {
                (false, trimmed.split_whitespace().map(|s| s.to_string()).collect())
            }
        }
    }
}

pub fn bot_agent_command(bot: &Bot) -> String {
    let base = bot
        .rex_command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("claude");
    if !base.eq_ignore_ascii_case("claude") {
        return base.to_string();
    }
    let mut parts = vec!["claude".to_string()];
    if let Some(model) = bot.rex_model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        parts.push("--model".to_string());
        parts.push(model.to_string());
    }
    if let Some(effort) = bot.rex_effort.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        parts.push("--effort".to_string());
        parts.push(effort.to_string());
    }
    parts.join(" ")
}

pub async fn ensure_local_rex_server(settings: &AppSettings) -> Result<(), String> {
    if !settings.rex_server.trim().is_empty() {
        return Ok(());
    }
    let cli = resolve_rex_cli(settings)
        .ok_or_else(|| "Rex CLI not found. Set its path in Settings.".to_string())?;
    let output = run_rex_args(&cli, settings, &["server", "start"]).await?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "rex server start failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub async fn check_rex_status(settings: &AppSettings) -> RexStatusResponse {
    let server_target = {
        let s = settings.rex_server.trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_string())
        }
    };

    let Some(cli) = resolve_rex_cli(settings) else {
        return RexStatusResponse {
            available: false,
            cli_path: None,
            version: None,
            server_running: false,
            api_revision: None,
            session_count: 0,
            tailscale_state: None,
            server_target,
            skill_status: None,
            error: Some(
                "Rex CLI not found. Install Superlogical Rex or configure the Rex CLI path in Settings."
                    .to_string(),
            ),
        };
    };

    let cli_path_str = cli.to_string_lossy().to_string();

    let (version, mut api_revision) = match run_rex_args(&cli, settings, &["version"]).await {
        Ok(out) if out.status.success() => {
            parse_rex_version(&String::from_utf8_lossy(&out.stdout))
        }
        _ => (None, None),
    };

    let skill_status = match run_rex_args(&cli, settings, &["skill", "status"]).await {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
        Err(_) => None,
    };

    match run_rex_args(&cli, settings, &["api", "call", "server.status"]).await {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            match serde_json::from_str::<Value>(&stdout) {
                Ok(val) => {
                    if let Some(rev) = val.get("api_revision").and_then(|v| v.as_i64()) {
                        api_revision = Some(rev);
                    }
                    let session_count = val
                        .get("session_count")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    let tailscale_state = val
                        .get("tailscale")
                        .and_then(|t| t.get("state"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    RexStatusResponse {
                        available: true,
                        cli_path: Some(cli_path_str),
                        version,
                        server_running: true,
                        api_revision,
                        session_count,
                        tailscale_state,
                        server_target,
                        skill_status,
                        error: None,
                    }
                }
                Err(e) => RexStatusResponse {
                    available: false,
                    cli_path: Some(cli_path_str),
                    version,
                    server_running: false,
                    api_revision,
                    session_count: 0,
                    tailscale_state: None,
                    server_target,
                    skill_status,
                    error: Some(format!("Failed to parse Rex server.status: {e}")),
                },
            }
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let detail = if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                "Rex server is not reachable".to_string()
            };
            RexStatusResponse {
                available: false,
                cli_path: Some(cli_path_str),
                version,
                server_running: false,
                api_revision,
                session_count: 0,
                tailscale_state: None,
                server_target,
                skill_status,
                error: Some(detail),
            }
        }
        Err(e) => RexStatusResponse {
            available: false,
            cli_path: Some(cli_path_str),
            version,
            server_running: false,
            api_revision,
            session_count: 0,
            tailscale_state: None,
            server_target,
            skill_status,
            error: Some(e),
        },
    }
}

pub async fn setup_rex_skills(settings: &AppSettings) -> RexSkillSetupResponse {
    let Some(cli) = resolve_rex_cli(settings) else {
        return RexSkillSetupResponse {
            ok: false,
            output: "Rex CLI not found.".to_string(),
        };
    };

    match run_rex_args(&cli, settings, &["skill", "setup"]).await {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let combined = match (stdout.trim(), stderr.trim()) {
                ("", "") => String::new(),
                (a, "") => a.to_string(),
                ("", b) => b.to_string(),
                (a, b) => format!("{a}\n{b}"),
            };
            RexSkillSetupResponse {
                ok: out.status.success(),
                output: combined,
            }
        }
        Err(e) => RexSkillSetupResponse {
            ok: false,
            output: e,
        },
    }
}

async fn find_session_id(
    cli: &Path,
    settings: &AppSettings,
    label: &str,
) -> Result<Option<String>, String> {
    let out = run_rex_args(cli, settings, &["ls", "--json"]).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "rex ls failed".to_string()
        } else {
            stderr
        });
    }
    let val: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Failed to parse rex ls --json: {e}"))?;
    let sessions = val
        .get("sessions")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for s in sessions {
        let s_label = s.get("label").and_then(|v| v.as_str()).unwrap_or("");
        let s_id = s.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
        if (s_label == label || s_id == label) && !s_id.is_empty() {
            return Ok(Some(s_id.to_string()));
        }
    }
    Ok(None)
}

pub async fn ensure_session(
    settings: &AppSettings,
    label: &str,
    cwd: &Path,
) -> Result<String, String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;
    if let Some(existing_id) = find_session_id(&cli, settings, label).await? {
        return Ok(existing_id);
    }

    let cwd_str = cwd.to_string_lossy().to_string();
    let out = run_rex_args(
        &cli,
        settings,
        &["new", label, "--cwd", &cwd_str, "--keep-open", "--json"],
    )
    .await?;
    if !out.status.success() {
        // Race-safe fallback: check if another caller just created it
        if let Some(existing_id) = find_session_id(&cli, settings, label).await? {
            return Ok(existing_id);
        }
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("rex new {label} failed")
        } else {
            stderr
        });
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    if let Ok(val) = serde_json::from_str::<Value>(&stdout) {
        if let Some(id) = val.get("session_id").and_then(|v| v.as_str()) {
            return Ok(id.to_string());
        }
    }
    Ok(stdout.trim().to_string())
}

async fn fetch_block_program_status(
    cli: &Path,
    settings: &AppSettings,
    session_label: &str,
    block_ref: &str,
) -> RexProgramStatus {
    match run_rex_args(
        cli,
        settings,
        &[
            "block",
            "call",
            "-s",
            session_label,
            "-b",
            block_ref,
            "program_status",
        ],
    )
    .await
    {
        Ok(out) if out.status.success() => serde_json::from_slice::<Value>(&out.stdout)
            .map(|v| parse_program_status_json(&v))
            .unwrap_or_default(),
        _ => RexProgramStatus::default(),
    }
}

async fn fetch_block_ports(
    cli: &Path,
    settings: &AppSettings,
    session_label: &str,
    block_ref: &str,
) -> Vec<u16> {
    match run_rex_args(
        cli,
        settings,
        &["block", "call", "-s", session_label, "-b", block_ref, "ports"],
    )
    .await
    {
        Ok(out) if out.status.success() => serde_json::from_slice::<Value>(&out.stdout)
            .map(|v| parse_ports_json(&v))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

async fn list_session_blocks_raw(
    cli: &Path,
    settings: &AppSettings,
    session_label: &str,
) -> Result<Vec<Value>, String> {
    let out = run_rex_args(cli, settings, &["block", "ls", "-s", session_label, "--json"]).await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("rex block ls -s {session_label} failed")
        } else {
            stderr
        });
    }
    let val: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("Failed to parse rex block ls --json: {e}"))?;
    Ok(val
        .get("blocks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default())
}

pub async fn get_thread_state(
    settings: &AppSettings,
    session_label: &str,
    bots: &[Bot],
) -> RexThreadState {
    let Some(cli) = resolve_rex_cli(settings) else {
        return RexThreadState {
            available: false,
            session_label: session_label.to_string(),
            session_id: None,
            blocks: Vec::new(),
            error: Some("Rex CLI not found".to_string()),
        };
    };

    let session_id = match find_session_id(&cli, settings, session_label).await {
        Ok(Some(id)) => id,
        Ok(None) => {
            return RexThreadState {
                available: true,
                session_label: session_label.to_string(),
                session_id: None,
                blocks: Vec::new(),
                error: None,
            };
        }
        Err(e) => {
            return RexThreadState {
                available: false,
                session_label: session_label.to_string(),
                session_id: None,
                blocks: Vec::new(),
                error: Some(e),
            };
        }
    };

    let raw_blocks = match list_session_blocks_raw(&cli, settings, session_label).await {
        Ok(b) => b,
        Err(e) => {
            return RexThreadState {
                available: true,
                session_label: session_label.to_string(),
                session_id: Some(session_id),
                blocks: Vec::new(),
                error: Some(e),
            };
        }
    };

    let mut blocks = Vec::with_capacity(raw_blocks.len());
    for raw in raw_blocks {
        let block_id = raw
            .get("block_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if block_id.is_empty() {
            continue;
        }
        let label = raw
            .get("label")
            .and_then(|v| v.as_str())
            .unwrap_or(&block_id)
            .to_string();
        let flavor = raw
            .get("flavor")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let matched_bot = bots.iter().find(|b| {
            let expected = bot_block_label(b);
            expected.eq_ignore_ascii_case(&label)
        });

        let (status, ports) = tokio::join!(
            fetch_block_program_status(&cli, settings, session_label, &block_id),
            fetch_block_ports(&cli, settings, session_label, &block_id)
        );

        blocks.push(RexBlockInfo {
            block_id,
            label,
            flavor,
            bot_id: matched_bot.map(|b| b.id.clone()),
            bot_name: matched_bot.map(|b| b.name.clone()),
            status,
            ports,
        });
    }

    RexThreadState {
        available: true,
        session_label: session_label.to_string(),
        session_id: Some(session_id),
        blocks,
        error: None,
    }
}

pub async fn ensure_block(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
    command: &str,
    cwd: &Path,
    extra_env: &[(String, String)],
) -> Result<RexBlockInfo, String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;
    ensure_session(settings, session_label, cwd).await?;

    if let Ok(raw_blocks) = list_session_blocks_raw(&cli, settings, session_label).await {
        for raw in raw_blocks {
            let label = raw.get("label").and_then(|v| v.as_str()).unwrap_or("");
            if label.eq_ignore_ascii_case(block_label) {
                let block_id = raw
                    .get("block_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let flavor = raw
                    .get("flavor")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let (status, ports) = tokio::join!(
                    fetch_block_program_status(&cli, settings, session_label, &block_id),
                    fetch_block_ports(&cli, settings, session_label, &block_id)
                );
                return Ok(RexBlockInfo {
                    block_id,
                    label: label.to_string(),
                    flavor,
                    bot_id: None,
                    bot_name: None,
                    status,
                    ports,
                });
            }
        }
    }

    let mut cmd = build_rex_command(&cli, settings);
    cmd.args([
        "run",
        "-s",
        session_label,
        "--label",
        block_label,
        "--cwd",
        &cwd.to_string_lossy(),
        "--keep-open",
        "--focus=false",
    ]);

    let existing_path = extra_env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.as_str());
    let path_val = build_block_path_env(&cli, existing_path);
    cmd.arg("--env").arg(format!("PATH={path_val}"));

    for (k, v) in extra_env {
        if k == "PATH" || k.trim().is_empty() {
            continue;
        }
        cmd.arg("--env").arg(format!("{k}={v}"));
    }

    let (interactive, cmd_tokens) = expand_bot_command(command);
    if interactive {
        cmd.arg("--interactive");
    }
    cmd.arg("--json").arg("--");
    cmd.args(&cmd_tokens);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to spawn Rex block: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("rex run failed for block {block_label}")
        } else {
            stderr
        });
    }

    let val: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| json!({}));
    let block_id = val
        .get("block_id")
        .and_then(|v| v.as_str())
        .unwrap_or(block_label)
        .to_string();
    let label = val
        .get("label")
        .and_then(|v| v.as_str())
        .unwrap_or(block_label)
        .to_string();
    let flavor = val
        .get("flavor")
        .and_then(|v| v.as_str())
        .unwrap_or("com.superlogical.terminal.shell")
        .to_string();

    Ok(RexBlockInfo {
        block_id,
        label,
        flavor,
        bot_id: None,
        bot_name: None,
        status: RexProgramStatus::default(),
        ports: Vec::new(),
    })
}

pub async fn capture_block(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
    format: &str,
) -> Result<RexCaptureResponse, String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;
    let norm_format = if format.eq_ignore_ascii_case("html") {
        "html"
    } else {
        "text"
    };

    let mut args = vec![
        "capture",
        "-s",
        session_label,
        "-b",
        block_label,
        "--trim",
        "--unwrap",
    ];
    if norm_format == "html" {
        args.push("--format=html");
    }

    let (cap_res, status) = tokio::join!(
        run_rex_args(&cli, settings, &args),
        fetch_block_program_status(&cli, settings, session_label, block_label)
    );

    let out = cap_res?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("rex capture failed for {block_label}")
        } else {
            stderr
        });
    }

    Ok(RexCaptureResponse {
        session_label: session_label.to_string(),
        block_label: block_label.to_string(),
        format: norm_format.to_string(),
        content: String::from_utf8_lossy(&out.stdout).to_string(),
        status,
    })
}

pub async fn send_key(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
    key: &str,
) -> Result<(), String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("Key cannot be empty".to_string());
    }
    let out = run_rex_args(
        &cli,
        settings,
        &["send-key", "-s", session_label, "-b", block_label, trimmed],
    )
    .await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("rex send-key {trimmed} failed")
        } else {
            stderr
        });
    }
    Ok(())
}

pub async fn send_input(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
    text: &str,
    press_enter: bool,
    wait_for_idle: bool,
) -> Result<(), String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;

    if wait_for_idle {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let st = fetch_block_program_status(&cli, settings, session_label, block_label).await;
            if st.state != "working" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    if !text.is_empty() {
        let mut child = build_rex_command(&cli, settings)
            .args(["send", "-s", session_label, "-b", block_label])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to spawn rex send: {e}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .await
                .map_err(|e| format!("Failed to write to rex send stdin: {e}"))?;
            let _ = stdin.shutdown().await;
        }

        let out = child
            .wait_with_output()
            .await
            .map_err(|e| format!("Failed to wait on rex send: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if stderr.is_empty() {
                "rex send failed".to_string()
            } else {
                stderr
            });
        }
    }

    if press_enter {
        tokio::time::sleep(Duration::from_millis(30)).await;
        send_key(settings, session_label, block_label, "enter").await?;
    }

    Ok(())
}

pub async fn close_block(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
) -> Result<(), String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;
    let out = run_rex_args(
        &cli,
        settings,
        &["block", "close", "-s", session_label, block_label],
    )
    .await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("rex block close {block_label} failed")
        } else {
            stderr
        });
    }
    Ok(())
}

pub fn spawn_events_process(
    settings: &AppSettings,
    session_label: &str,
) -> Result<tokio::process::Child, String> {
    let cli = resolve_rex_cli(settings).ok_or_else(|| "Rex CLI not found".to_string())?;
    build_rex_command(&cli, settings)
        .args(["events", "-s", session_label, "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed to spawn rex events: {e}"))
}

pub fn normalize_rex_event(line: &str, session_label: &str) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let obj = val.as_object()?;

    let raw_type = obj
        .get("type")
        .or_else(|| obj.get("event"))
        .or_else(|| obj.get("method"))
        .and_then(|v| v.as_str())
        .unwrap_or("event");

    let block_id = obj
        .get("block_id")
        .or_else(|| obj.get("data").and_then(|d| d.get("block_id")))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let block_label = obj
        .get("block_label")
        .or_else(|| obj.get("label"))
        .or_else(|| obj.get("data").and_then(|d| d.get("label")))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let nested_name = obj
        .get("name")
        .or_else(|| obj.get("event_name"))
        .or_else(|| obj.get("data").and_then(|d| d.get("name")))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let is_program_status = raw_type.contains("program_status")
        || nested_name.contains("program_status")
        || obj.get("program_status").is_some()
        || obj
            .get("data")
            .and_then(|d| d.get("records"))
            .is_some();

    if is_program_status {
        let status_source = obj
            .get("program_status")
            .or_else(|| obj.get("payload"))
            .or_else(|| obj.get("data"))
            .unwrap_or(&val);
        let status = parse_program_status_json(status_source);
        return Some(json!({
            "type": "program_status",
            "session_label": session_label,
            "block_id": block_id,
            "block_label": block_label,
            "status": status,
            "raw_type": raw_type,
        }));
    }

    Some(json!({
        "type": raw_type,
        "session_label": session_label,
        "block_id": block_id,
        "block_label": block_label,
        "data": val,
    }))
}

fn is_claude_chrome_line(trimmed: &str) -> bool {
    let t = trimmed.trim_start();
    t.starts_with('─')
        || t.starts_with('❯')
        || t.starts_with('⏵')
        || t.starts_with("ctx:")
        || t.starts_with("5h:")
        || t.starts_with("✻")
        || t.starts_with("✽")
        || t.starts_with("✶")
        || t.starts_with("·")
        || t.starts_with("ldixon@")
        || t.contains("⏵⏵")
}

fn is_claude_tool_header(text: &str) -> bool {
    let first = text.trim();
    match first.find('(') {
        Some(idx) => {
            let name = &first[..idx];
            first.ends_with(')')
                && !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        }
        None => false,
    }
}

/// Claude Code marks assistant text with "⏺ ", tool calls with "⏺ Name(args)",
/// and tool output with "⎿". Only the text blocks after the latest echoed prompt
/// are the reply; banner, separators, status footer and tool output are dropped.
pub(crate) fn extract_claude_reply(screen: &str, prompt: &str) -> String {
    let lines: Vec<&str> = screen.lines().collect();
    let probe: String = prompt
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
        .chars()
        .take(40)
        .collect();
    let start = if probe.is_empty() {
        0
    } else {
        lines
            .iter()
            .rposition(|l| l.contains(probe.as_str()))
            .map(|i| i + 1)
            .unwrap_or(0)
    };

    let mut blocks: Vec<Vec<String>> = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for raw in &lines[start..] {
        let trimmed = raw.trim_end();
        if trimmed.trim_start().starts_with('⎿') {
            if let Some(b) = current.take() {
                blocks.push(b);
            }
            continue;
        }
        if is_claude_chrome_line(trimmed) {
            if let Some(b) = current.take() {
                blocks.push(b);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("⏺ ") {
            if let Some(b) = current.take() {
                blocks.push(b);
            }
            current = Some(vec![rest.to_string()]);
        } else if let Some(block) = current.as_mut() {
            let continued = trimmed.strip_prefix("  ").unwrap_or(trimmed);
            block.push(continued.to_string());
        }
    }
    if let Some(b) = current.take() {
        blocks.push(b);
    }

    blocks
        .into_iter()
        .filter(|b| !b.first().is_some_and(|f| is_claude_tool_header(f)))
        .map(|b| b.join("\n").trim().to_string())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

async fn wait_for_claude_prompt(settings: &AppSettings, session_label: &str, block_label: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Ok(cap) = capture_block(settings, session_label, block_label, "text").await {
            if cap.content.lines().any(|l| l.trim_start().starts_with('❯')) {
                tokio::time::sleep(Duration::from_millis(800)).await;
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

pub(crate) fn extract_capture_delta(before: &str, after: &str, prompt: &str) -> String {
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();

    let mut common = 0usize;
    let max_common = before_lines.len().min(after_lines.len());
    while common < max_common && before_lines[common] == after_lines[common] {
        common += 1;
    }

    let mut delta_lines: Vec<&str> = if common > 0 && common < after_lines.len() {
        after_lines[common..].to_vec()
    } else if before_lines == after_lines {
        Vec::new()
    } else {
        // Screen scrolled: try matching the last non-empty line of `before` inside `after`
        if let Some(anchor) = before_lines.iter().rev().find(|l| !l.trim().is_empty()) {
            if let Some(pos) = after_lines.iter().rposition(|l| l == anchor) {
                after_lines[pos + 1..].to_vec()
            } else {
                after_lines
            }
        } else {
            after_lines
        }
    };

    // Strip leading blank lines and echoed prompt lines
    let prompt_first_line = prompt.lines().next().unwrap_or("").trim();
    while let Some(first) = delta_lines.first() {
        let t = first.trim();
        if t.is_empty() {
            delta_lines.remove(0);
            continue;
        }
        if !prompt_first_line.is_empty()
            && (t == prompt_first_line
                || t.ends_with(prompt_first_line)
                || t.contains(prompt_first_line))
            && t.len() <= prompt_first_line.len() + 24
        {
            delta_lines.remove(0);
            continue;
        }
        break;
    }

    while delta_lines.last().is_some_and(|l| l.trim().is_empty()) {
        delta_lines.pop();
    }

    delta_lines.join("\n")
}

pub async fn run_rex_bot_turn(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
    bot_command: &str,
    cwd: &Path,
    extra_env: &[(String, String)],
    prompt: &str,
    delta_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> Result<String, String> {
    ensure_local_rex_server(settings).await?;
    let block = ensure_block(
        settings,
        session_label,
        block_label,
        bot_command,
        cwd,
        extra_env,
    )
    .await?;

    let is_claude = bot_command.trim().to_ascii_lowercase().starts_with("claude");
    if is_claude {
        wait_for_claude_prompt(settings, session_label, block_label).await;
    }
    let before_text = capture_block(settings, session_label, block_label, "text")
        .await
        .map(|c| c.content)
        .unwrap_or_default();
    let reply_of = |screen: &str| {
        if is_claude {
            extract_claude_reply(screen, prompt)
        } else {
            extract_capture_delta(&before_text, screen, prompt)
        }
    };

    send_input(settings, session_label, block_label, prompt, true, true).await?;

    let mut events_child = spawn_events_process(settings, session_label).ok();
    let mut event_lines = events_child
        .as_mut()
        .and_then(|c| c.stdout.take())
        .map(|stdout| BufReader::new(stdout).lines());

    let started = Instant::now();
    let max_duration = Duration::from_secs(600);
    let mut poll_interval = tokio::time::interval(Duration::from_millis(900));
    poll_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let mut saw_working = false;
    let mut last_delta = String::new();
    let mut emitted_len = 0usize;
    let mut stable_ticks: u32 = 0;
    let mut last_blocked_key: Option<String> = None;

    let emit_chunk = |tx: &Option<tokio::sync::mpsc::UnboundedSender<String>>, chunk: &str| {
        if let Some(tx) = tx {
            if !chunk.is_empty() {
                let _ = tx.send(chunk.to_string());
            }
        }
    };

    loop {
        if started.elapsed() >= max_duration {
            break;
        }

        let mut event_status: Option<RexProgramStatus> = None;

        tokio::select! {
            _ = poll_interval.tick() => {}
            line_res = async {
                match event_lines.as_mut() {
                    Some(lines) => lines.next_line().await,
                    None => std::future::pending().await,
                }
            } => {
                match line_res {
                    Ok(Some(line)) => {
                        if let Some(ev) = normalize_rex_event(&line, session_label) {
                            let ev_type = ev.get("type").and_then(|v| v.as_str()).unwrap_or("");
                            let ev_block_id = ev.get("block_id").and_then(|v| v.as_str());
                            let ev_block_label = ev.get("block_label").and_then(|v| v.as_str());
                            let matches_block = ev_block_id == Some(block.block_id.as_str())
                                || ev_block_label.is_some_and(|l| l.eq_ignore_ascii_case(block_label));
                            if ev_type == "program_status" && matches_block {
                                if let Some(st) = ev.get("status").and_then(|v| serde_json::from_value::<RexProgramStatus>(v.clone()).ok()) {
                                    event_status = Some(st);
                                }
                            }
                        }
                    }
                    Ok(None) | Err(_) => {
                        event_lines = None;
                    }
                }
            }
        }

        let cap = capture_block(settings, session_label, block_label, "text").await;
        let (current_text, status) = match cap {
            Ok(c) => (c.content, event_status.unwrap_or(c.status)),
            Err(_) => (
                String::new(),
                event_status.unwrap_or_default(),
            ),
        };

        let delta = reply_of(&current_text);
        if delta != last_delta {
            if delta.starts_with(&last_delta) && delta.len() > emitted_len {
                emit_chunk(&delta_tx, &delta[emitted_len..]);
                emitted_len = delta.len();
            } else if !delta.is_empty() && last_delta.is_empty() {
                emit_chunk(&delta_tx, &delta);
                emitted_len = delta.len();
            }
            last_delta = delta;
            stable_ticks = 0;
        } else if !last_delta.is_empty() {
            stable_ticks += 1;
        }

        match status.state.as_str() {
            "working" => {
                saw_working = true;
                stable_ticks = 0;
            }
            "blocked" => {
                saw_working = true;
                let kind = status.kind.as_deref().unwrap_or("input");
                let msg = status
                    .msg
                    .as_deref()
                    .or(status.title.as_deref())
                    .unwrap_or("Waiting for user approval in Rex terminal");
                let key = format!("{kind}:{msg}");
                if last_blocked_key.as_deref() != Some(&key) {
                    emit_chunk(&delta_tx, &format!("\n[blocked: {kind}] {msg}\n"));
                    last_blocked_key = Some(key);
                }
            }
            "done" => {
                break;
            }
            "error" => {
                let err_msg = status
                    .msg
                    .as_deref()
                    .or(status.title.as_deref())
                    .unwrap_or("Rex terminal reported an error");
                if last_delta.is_empty() {
                    return Err(err_msg.to_string());
                }
                break;
            }
            _ => {
                if saw_working && stable_ticks >= 2 {
                    break;
                }
                if !saw_working && !last_delta.is_empty() && stable_ticks >= 4 && started.elapsed() >= Duration::from_secs(3) {
                    break;
                }
            }
        }
    }

    if let Some(mut child) = events_child {
        let _ = child.kill().await;
    }

    // Final capture to ensure we return the freshest text
    if let Ok(final_cap) = capture_block(settings, session_label, block_label, "text").await {
        let final_delta = reply_of(&final_cap.content);
        if !final_delta.is_empty() {
            if final_delta.starts_with(&last_delta) && final_delta.len() > emitted_len {
                emit_chunk(&delta_tx, &final_delta[emitted_len..]);
            }
            return Ok(final_delta);
        }
    }

    Ok(last_delta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn test_resolve_rex_cli_prefers_configured_path() {
        let tmp = std::env::temp_dir().join(format!("clankers-rex-cli-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let fake_cli = tmp.join("rex-custom");
        fs::write(&fake_cli, "#!/bin/sh\necho rex 1.0.1\n").unwrap();

        let mut settings = AppSettings::default();
        settings.rex_cli_path = fake_cli.to_string_lossy().to_string();

        let resolved = resolve_rex_cli(&settings).expect("should resolve configured cli");
        assert_eq!(resolved, fake_cli);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_parse_rex_version() {
        let sample = "rex 1.0.1\ncommit: fd6318a2\nbuilt: 2026-12-03T16:21:45Z\napi: revision 31 (supports 0 to 31)\n";
        let (ver, rev) = parse_rex_version(sample);
        assert_eq!(ver.as_deref(), Some("rex 1.0.1"));
        assert_eq!(rev, Some(31));
    }

    #[test]
    fn test_parse_program_status_osc7501_records() {
        let payload = json!({
            "records": [
                {
                    "state": "idle",
                    "app": "zsh",
                    "updated_at": "2026-12-06T22:00:00Z"
                },
                {
                    "state": "blocked",
                    "kind": "permission",
                    "title": "Run shell command",
                    "msg": "Allow cargo test?",
                    "effective_app": "claude",
                    "progress": 50,
                    "updated_at": "2026-12-06T22:01:00Z"
                }
            ]
        });

        let status = parse_program_status_json(&payload);
        assert_eq!(status.state, "blocked");
        assert_eq!(status.kind.as_deref(), Some("permission"));
        assert_eq!(status.title.as_deref(), Some("Run shell command"));
        assert_eq!(status.msg.as_deref(), Some("Allow cargo test?"));
        assert_eq!(status.app.as_deref(), Some("claude"));
        assert_eq!(status.progress, Some(50));
        assert_eq!(status.updated_at.as_deref(), Some("2026-12-06T22:01:00Z"));

        let empty = parse_program_status_json(&json!({ "records": [] }));
        assert_eq!(empty.state, "idle");
        assert!(empty.kind.is_none());
    }

    #[test]
    fn test_parse_ports_json_various_shapes() {
        let flat = json!({ "status": "ok", "ports": [5173, 47821, 5173, 0] });
        assert_eq!(parse_ports_json(&flat), vec![5173, 47821]);

        let objects = json!({
            "ports": [
                { "port": 3000, "pid": 123 },
                { "local_port": 8080 }
            ]
        });
        assert_eq!(parse_ports_json(&objects), vec![3000, 8080]);
    }

    #[test]
    fn test_extract_capture_delta_strips_prefix_and_echoed_prompt() {
        let before = "Welcome to Claude Code\n> ";
        let after = "Welcome to Claude Code\n> Summarize the diff\n\nHere is the summary:\n- Added rex.rs\n- Added tests\n";
        let delta = extract_capture_delta(before, after, "Summarize the diff");
        assert_eq!(delta, "Here is the summary:\n- Added rex.rs\n- Added tests");

        // Scroll case where prefix no longer matches from line 0
        let scrolled_after = "earlier line\n> \n> Summarize the diff\nDone!";
        let scrolled_delta = extract_capture_delta(before, scrolled_after, "Summarize the diff");
        assert_eq!(scrolled_delta, "Done!");
    }

    #[test]
    fn test_normalize_rex_event_program_status_and_lifecycle() {
        let status_line = r#"{"type":"block_event","name":"com.superlogical.terminal.program_status","block_id":"block:123","label":"builder","data":{"records":[{"state":"working","app":"claude","msg":"Editing rex.rs"}]}}"#;
        let ev = normalize_rex_event(status_line, "clankers-demo").expect("should normalize");
        assert_eq!(ev["type"], "program_status");
        assert_eq!(ev["session_label"], "clankers-demo");
        assert_eq!(ev["block_id"], "block:123");
        assert_eq!(ev["block_label"], "builder");
        assert_eq!(ev["status"]["state"], "working");
        assert_eq!(ev["status"]["app"], "claude");
        assert_eq!(ev["status"]["msg"], "Editing rex.rs");

        let created_line = r#"{"type":"block_created","block_id":"block:456","label":"qa"}"#;
        let ev2 = normalize_rex_event(created_line, "clankers-demo").expect("should normalize");
        assert_eq!(ev2["type"], "block_created");
        assert_eq!(ev2["block_id"], "block:456");
        assert_eq!(ev2["block_label"], "qa");

        assert!(normalize_rex_event("not json", "clankers-demo").is_none());
        assert!(normalize_rex_event("   ", "clankers-demo").is_none());
    }

    #[test]
    fn test_session_and_block_label_helpers() {
        let mut thread = Thread {
            id: "thread-1".into(),
            title: "Rex Integration".into(),
            slug: "rex-integration".into(),
            topic: String::new(),
            status: "active".into(),
            created_by_bot_id: None,
            origin_message_id: None,
            pinned: false,
            unread_count: 0,
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            participants: vec![],
            parent_thread_id: None,
            parent_message_id: None,
            side_thread_count: 0,
            message_count: 0,
            decision_id: None,
            decision_count: 0,
            open_decision_count: 0,
            execution_mode: "orchestrated".into(),
            acp_working_dir: None,
            workflow: None,
            projects: vec![],
            rex_session_label: None,
        };
        assert_eq!(thread_session_label(&thread), "clankers-rex-integration");
        thread.rex_session_label = Some("custom-session".into());
        assert_eq!(thread_session_label(&thread), "custom-session");

        let bot = Bot {
            id: "bot-1".into(),
            name: "QA Reviewer!".into(),
            shape: "square".into(),
            color: "#fc2c3e".into(),
            description: String::new(),
            system_prompt: String::new(),
            is_private: true,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: String::new(),
            voice_speed: String::new(),
            language: String::new(),
            computer_status: "asleep".into(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            role: "specialist".into(),
            provider: Some("rex".into()),
            model: None,
            working_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
            rex_command: Some("claude".into()),
            rex_model: None,
            rex_effort: None,
        };
        assert_eq!(bot_block_label(&bot), "qa-reviewer");
    }

    #[test]
    fn test_db_rex_persistence_roundtrip() {
        use crate::db::Database;
        use crate::models::{CreateBotReq, CreateThreadReq, PatchSettingsReq, UpdateBotReq};

        let db = Database::open_in_memory().unwrap();

        let patched = db
            .patch_settings(PatchSettingsReq {
                rex_cli_path: Some("/usr/local/bin/rex".into()),
                rex_server: Some("workstation".into()),
                rex_enabled: Some(false),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(patched.rex_cli_path, "/usr/local/bin/rex");
        assert_eq!(patched.rex_server, "workstation");
        assert!(!patched.rex_enabled);

        let bot = db
            .create_bot(CreateBotReq {
                name: "Rex Builder".into(),
                shape: "hexagon".into(),
                color: "#1884fc".into(),
                description: "Runs in Rex".into(),
                system_prompt: String::new(),
                role: None,
                provider: Some("rex".into()),
                model: None,
                working_dir: None,
                antigravity_model: None,
                rex_command: Some("claude".into()),
                rex_model: None,
                rex_effort: None,
            })
            .unwrap();
        assert_eq!(bot.rex_command.as_deref(), Some("claude"));

        let updated_bot = db
            .update_bot(
                &bot.id,
                UpdateBotReq {
                    rex_command: Some(Some("agy".into())),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated_bot.rex_command.as_deref(), Some("agy"));

        let thread = db
            .create_thread(CreateThreadReq {
                title: "Rex Room".into(),
                slug: Some("rex-room".into()),
                topic: None,
                participant_ids: vec![bot.id.clone()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        assert!(thread.rex_session_label.is_none());
        db.set_thread_rex_session_label(&thread.id, "clankers-rex-room")
            .unwrap();
        let reloaded = db.get_thread(&thread.id).unwrap().unwrap();
        assert_eq!(reloaded.rex_session_label.as_deref(), Some("clankers-rex-room"));
    }

    #[test]
    fn test_expand_bot_command_presets() {
        assert_eq!(expand_bot_command("claude"), (false, vec!["claude".to_string()]));
        assert_eq!(expand_bot_command("agy"), (false, vec!["agy".to_string()]));
        assert_eq!(expand_bot_command("zsh"), (true, vec!["zsh".to_string()]));
        assert_eq!(expand_bot_command("shell"), (true, vec!["zsh".to_string()]));
        assert_eq!(expand_bot_command("ZSH"), (true, vec!["zsh".to_string()]));
        assert_eq!(
            expand_bot_command("python3 -m http.server 8080"),
            (
                false,
                vec![
                    "python3".to_string(),
                    "-m".to_string(),
                    "http.server".to_string(),
                    "8080".to_string(),
                ]
            )
        );
        assert_eq!(
            expand_bot_command("echo hi && ls"),
            (
                false,
                vec![
                    "sh".to_string(),
                    "-c".to_string(),
                    "echo hi && ls".to_string(),
                ]
            )
        );
    }
}

#[cfg(test)]
mod bot_agent_command_tests {
    use super::*;
    use crate::models::Bot;

    fn rex_bot(command: Option<&str>, model: Option<&str>, effort: Option<&str>) -> Bot {
        Bot {
            id: "bot-x".into(),
            name: "Reviewer".into(),
            shape: "square".into(),
            color: "blue".into(),
            description: String::new(),
            system_prompt: String::new(),
            is_private: false,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: String::new(),
            voice_speed: String::new(),
            language: String::new(),
            computer_status: String::new(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            role: "specialist".into(),
            provider: Some("rex".into()),
            model: None,
            working_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
            rex_command: command.map(str::to_string),
            rex_model: model.map(str::to_string),
            rex_effort: effort.map(str::to_string),
        }
    }

    #[test]
    fn claude_command_carries_model_and_effort() {
        let bot = rex_bot(None, Some("opus"), Some("high"));
        assert_eq!(bot_agent_command(&bot), "claude --model opus --effort high");
    }

    #[test]
    fn claude_command_without_overrides_uses_cli_defaults() {
        let bot = rex_bot(Some("claude"), None, None);
        assert_eq!(bot_agent_command(&bot), "claude");
    }

    #[test]
    fn non_claude_command_ignores_model_and_effort() {
        let bot = rex_bot(Some("agy"), Some("opus"), Some("high"));
        assert_eq!(bot_agent_command(&bot), "agy");
    }
}

#[cfg(test)]
mod claude_reply_extraction_tests {
    use super::*;

    const BANNER_AND_ANSWER: &str = "\
 ▐▛███▛█   Claude Code v2.1.337
▝▜██████▀  Haiku 5.5 with low effort · Claude API
 ▝▝   ▝▝   ~/…/clankers/.claude/worktrees/rex-default-headless/backend
────────────────────────────────────────────────────────────────────────
❯ Reply with exactly the word PONG and nothing else.
────────────────────────────────────────────────────────────────────────
⏺ PONG
────────────────────────────────────────────────────────────────────────
❯ 
────────────────────────────────────────────────────────────────────────
   ldixon@K4H6KJ6VHD  backend   Haiku 5.5 (high) • ⎇ claude/rex-default-headl…
  ctx: 53k (13%) • $0.0108
  ⏵⏵ auto mode on (shift+tab to cycle)";

    #[test]
    fn extracts_only_the_assistant_text_from_a_real_capture() {
        let prompt = "Reply with exactly the word PONG and nothing else.";
        assert_eq!(extract_claude_reply(BANNER_AND_ANSWER, prompt), "PONG");
    }

    #[test]
    fn returns_empty_while_only_the_banner_and_echoed_prompt_are_on_screen() {
        let screen = "\
 ▐▛███▛█   Claude Code v2.1.337
▝▜██████▀  Haiku 5.5 with low effort · Claude API
────────────────────────────────────────
❯ Summarize the repo
────────────────────────────────────────
✻ Thinking…";
        assert_eq!(extract_claude_reply(screen, "Summarize the repo"), "");
    }

    #[test]
    fn keeps_multi_line_answers_and_drops_tool_calls_and_output() {
        let screen = "\
❯ List the files
────────────────────────────────────────
⏺ Bash(ls -la)
  ⎿  total 8
     drwxr-xr-x  2 ldixon
⏺ Here are the files:
  - rex.rs
  - models.rs
────────────────────────────────────────
❯ ";
        assert_eq!(
            extract_claude_reply(screen, "List the files"),
            "Here are the files:\n- rex.rs\n- models.rs"
        );
    }

    #[test]
    fn uses_the_latest_turn_when_earlier_answers_are_still_visible() {
        let screen = "\
❯ Reply with exactly the word PONG and nothing else.
⏺ PONG
❯ Reply with exactly the word PONG2 and nothing else.
────────────────────────────────────────
⏺ PONG2
❯ ";
        assert_eq!(
            extract_claude_reply(screen, "Reply with exactly the word PONG2 and nothing else."),
            "PONG2"
        );
    }
}
