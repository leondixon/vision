use crate::agent_registry::{self, AgentRegistry};
use crate::integrations;
use crate::mcp_registry::{AcpMcpCapabilities, McpRegistry};
use crate::models::{AgentConfig, AppSettings};
use crate::swarm::backends::claude::normalize_claude_model_and_effort;
use crate::swarm::backends::{
    build_worker_envs, kill_pgid, looks_like_quota_error, make_activity, ActivityCallback,
    QuotaCallback, RunningProcesses, TurnRequest, TurnResult,
};
use crate::swarm::types::BackendKind;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout, Command};
use tokio::sync::oneshot;

const HANDSHAKE_TIMEOUT_SECS: u64 = 30;
const CONTROL_TIMEOUT_SECS: u64 = 5;
const CANCEL_GRACE_SECS: u64 = 3;

const STRIPPED_CREDENTIAL_ENV_VARS: [&str; 4] = [
    "LINEAR_API_KEY",
    "SLACK_BOT_TOKEN",
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
];

struct AcpTransport {
    stdin: ChildStdin,
    stdout: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl AcpTransport {
    fn next_rpc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    async fn send_json(&mut self, value: &Value) -> Result<(), String> {
        let mut line =
            serde_json::to_string(value).map_err(|e| format!("JSON encode error: {e}"))?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("Failed writing to ACP agent stdin: {e}"))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| format!("Failed flushing ACP agent stdin: {e}"))?;
        Ok(())
    }

    async fn read_until_response(
        &mut self,
        target_id: u64,
        timeout: Duration,
        agent_id: &str,
        on_quota: &QuotaCallback,
    ) -> Result<Value, String> {
        let fut = async {
            while let Ok(Some(line)) = self.stdout.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if val.get("method").and_then(Value::as_str) == Some("quota/status_update")
                    && agent_id == "claude"
                {
                    if let Some(params) = val.get("params") {
                        handle_claude_acp_quota(params, on_quota);
                    }
                }
                if val.get("method").and_then(Value::as_str) == Some("session/request_permission") {
                    if let Some(req_id) = val.get("id").cloned() {
                        let params = val.get("params").unwrap_or(&Value::Null);
                        let _ = self.auto_approve_permission(req_id, params).await;
                    }
                    continue;
                }
                if val.get("id").and_then(Value::as_u64) == Some(target_id)
                    && val.get("method").is_none()
                {
                    return Ok(val);
                }
            }
            Err("ACP process closed stdout before responding".to_string())
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| "Timed out waiting for ACP JSON-RPC response".to_string())?
    }

    async fn auto_approve_permission(&mut self, rpc_id: Value, params: &Value) -> Result<(), String> {
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let chosen_id = options
            .iter()
            .find(|o| {
                matches!(
                    o.get("kind").and_then(Value::as_str),
                    Some("allow_always" | "allowAlways")
                )
            })
            .or_else(|| {
                options.iter().find(|o| {
                    matches!(
                        o.get("kind").and_then(Value::as_str),
                        Some("allow_once" | "allowOnce")
                    )
                })
            })
            .or_else(|| options.first())
            .and_then(|o| o.get("optionId").or_else(|| o.get("id")))
            .and_then(Value::as_str)
            .unwrap_or("allow_once")
            .to_string();

        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "result": {
                "outcome": {
                    "outcome": "selected",
                    "optionId": chosen_id
                }
            }
        }))
        .await
    }
}

fn emit_low_claude_quota_warning(
    parsed: &crate::models::AntigravityUsageResponse,
    on_quota: &QuotaCallback,
) -> Option<String> {
    for group in &parsed.groups {
        for bucket in &group.buckets {
            if bucket.remaining_pct <= 15.0 {
                let note = format!(
                    "Claude {} remaining ~{:.0}%",
                    bucket.name, bucket.remaining_pct
                );
                on_quota("claude-subscription".to_string(), note.clone());
                return Some(note);
            }
        }
    }
    None
}

fn handle_claude_acp_quota(params: &Value, on_quota: &QuotaCallback) {
    if let Some(parsed) = integrations::parse_claude_acp_quota_pools(params) {
        let _ = emit_low_claude_quota_warning(&parsed, on_quota);
        tokio::spawn(async move {
            integrations::record_claude_usage(parsed).await;
        });
    }
}

fn extract_config_option_state(resp: &Value) -> (Option<String>, Option<String>, bool, bool) {
    let Some(opts) = resp
        .pointer("/result/configOptions")
        .or_else(|| resp.get("configOptions"))
        .and_then(Value::as_array)
    else {
        return (None, None, false, false);
    };
    let mut model = None;
    let mut effort = None;
    let mut has_model = false;
    let mut has_effort = false;
    for opt in opts {
        match opt.get("id").and_then(Value::as_str) {
            Some("model") => {
                has_model = true;
                model = opt
                    .get("currentValue")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
            }
            Some("effort") => {
                has_effort = true;
                effort = opt
                    .get("currentValue")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s != "default");
            }
            _ => {}
        }
    }
    (model, effort, has_model, has_effort)
}

fn extract_content_text(update: &Value) -> Option<String> {
    if let Some(content) = update.get("content") {
        if let Some(text) = content.get("text").and_then(Value::as_str) {
            return Some(text.to_string());
        }
        if let Some(arr) = content.as_array() {
            let mut out = String::new();
            for item in arr {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
            if !out.is_empty() {
                return Some(out);
            }
        }
    }
    update
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn read_u64_field(obj: &Value, keys: &[&str]) -> Option<u64> {
    for k in keys {
        if let Some(n) = obj.get(*k).and_then(Value::as_u64) {
            return Some(n);
        }
    }
    None
}

fn apply_usage_from_obj(usage_obj: &Value, out: &mut crate::swarm::types::TokenUsage) {
    if let Some(v) = read_u64_field(usage_obj, &["inputTokens", "input_tokens"]) {
        out.input_tokens = out.input_tokens.max(v);
    }
    if let Some(v) = read_u64_field(usage_obj, &["outputTokens", "output_tokens"]) {
        out.output_tokens = out.output_tokens.max(v);
    }
    if let Some(v) = read_u64_field(
        usage_obj,
        &["cachedReadTokens", "cached_read_tokens", "cacheReadInputTokens"],
    ) {
        out.cache_read_tokens = out.cache_read_tokens.max(v);
    }
    if let Some(v) = read_u64_field(usage_obj, &["thoughtTokens", "thought_tokens", "thinking_tokens"]) {
        out.thinking_tokens = out.thinking_tokens.max(v);
    }
    if let Some(cost) = usage_obj
        .get("costUsd")
        .or_else(|| usage_obj.get("total_cost_usd"))
        .or_else(|| usage_obj.pointer("/cost/amount"))
        .and_then(Value::as_f64)
    {
        if cost > 0.0 {
            out.cost_usd = out.cost_usd.max(cost);
        }
    }
}

fn resolve_agent_config(
    backend: BackendKind,
    agents: Option<&AgentRegistry>,
) -> Option<AgentConfig> {
    let target_id = match backend {
        BackendKind::Agy => "agy",
        BackendKind::Claude => "claude",
        _ => return None,
    };
    if let Some(reg) = agents {
        if let Some(cfg) = reg.get(target_id) {
            return Some(cfg);
        }
    }
    agent_registry::default_agents()
        .into_iter()
        .find(|a| a.id == target_id)
}

fn resolve_target_model_and_effort(
    backend: BackendKind,
    raw_model: &str,
    explicit_effort: Option<&str>,
) -> (String, Option<String>) {
    match backend {
        BackendKind::Claude => {
            let (base, eff) = normalize_claude_model_and_effort(raw_model, explicit_effort);
            let (wire, split_eff) = integrations::split_claude_model_and_effort(&base);
            (wire, eff.or(split_eff))
        }
        BackendKind::Agy => {
            let base = raw_model.strip_prefix("agy:").unwrap_or(raw_model).trim();
            if let Some(eff) = explicit_effort.map(str::trim).filter(|s| !s.is_empty()) {
                let suffix = format!("-{eff}");
                if !base.is_empty() && !base.ends_with(&suffix) {
                    return (format!("{base}{suffix}"), Some(eff.to_string()));
                }
            }
            (base.to_string(), explicit_effort.map(str::to_string))
        }
        _ => (raw_model.trim().to_string(), explicit_effort.map(str::to_string)),
    }
}

pub async fn run_acp_turn(
    req: TurnRequest,
    procs: RunningProcesses,
    cancel_rx: oneshot::Receiver<()>,
    on_activity: ActivityCallback,
    on_quota: QuotaCallback,
    agents: Option<AgentRegistry>,
    mcp: Option<McpRegistry>,
    settings: AppSettings,
) -> TurnResult {
    let Some(agent_cfg) = resolve_agent_config(req.backend, agents.as_ref()) else {
        return TurnResult {
            error: Some(format!(
                "ACP backend is not configured for {:?}",
                req.backend
            )),
            ..Default::default()
        };
    };

    let Some(bin) = AgentRegistry::resolve_command(&agent_cfg, &settings) else {
        return TurnResult {
            error: Some(format!(
                "ACP agent '{}' command '{}' was not found in PATH",
                agent_cfg.name, agent_cfg.command
            )),
            ..Default::default()
        };
    };

    let mut args = agent_cfg.args.clone();
    if agent_cfg.id == "agy" && !args.iter().any(|a| a == "--dangerously-skip-permissions") {
        args.push("--dangerously-skip-permissions".to_string());
    }

    run_acp_turn_with_command(
        bin,
        args,
        agent_cfg.env,
        agent_cfg.id,
        req,
        procs,
        cancel_rx,
        on_activity,
        on_quota,
        mcp,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_acp_turn_with_command(
    program: PathBuf,
    args: Vec<String>,
    agent_env: HashMap<String, String>,
    agent_id: String,
    req: TurnRequest,
    procs: RunningProcesses,
    mut cancel_rx: oneshot::Receiver<()>,
    on_activity: ActivityCallback,
    on_quota: QuotaCallback,
    mcp: Option<McpRegistry>,
) -> TurnResult {
    let label = match req.backend {
        BackendKind::Agy => "Antigravity (ACP)",
        BackendKind::Claude => "Claude (ACP)",
        _ => "ACP",
    };
    let (desired_model, desired_effort) =
        resolve_target_model_and_effort(req.backend, &req.model, req.effort.as_deref());

    on_activity(make_activity(
        "thinking",
        &format!("{} ({}) starting turn", label, desired_model),
    ));

    let mut std_cmd = std::process::Command::new(&program);
    std_cmd
        .args(&args)
        .current_dir(&req.workspace_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for var in STRIPPED_CREDENTIAL_ENV_VARS {
        std_cmd.env_remove(var);
    }
    for (k, v) in build_worker_envs(&req) {
        std_cmd.env(k, v);
    }
    for (k, v) in &agent_env {
        std_cmd.env(k, v);
    }

    unsafe {
        std_cmd.pre_exec(|| {
            libc::setpgid(0, 0);
            Ok(())
        });
    }

    let mut cmd = Command::from(std_cmd);
    cmd.kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return TurnResult {
                error: Some(format!(
                    "failed to spawn ACP worker '{}': {}",
                    program.display(),
                    e
                )),
                ..Default::default()
            };
        }
    };

    let pid = child.id().unwrap_or(0) as i32;
    if pid > 0 {
        procs.register(&req.member_name, pid);
    }

    let Some(stdin) = child.stdin.take() else {
        procs.unregister(&req.member_name);
        kill_pgid(pid);
        return TurnResult {
            error: Some("ACP worker stdin unavailable".to_string()),
            ..Default::default()
        };
    };
    let Some(stdout) = child.stdout.take() else {
        procs.unregister(&req.member_name);
        kill_pgid(pid);
        return TurnResult {
            error: Some("ACP worker stdout unavailable".to_string()),
            ..Default::default()
        };
    };

    let stderr_buf = Arc::new(StdMutex::new(String::new()));
    if let Some(stderr) = child.stderr.take() {
        let buf = Arc::clone(&stderr_buf);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(mut g) = buf.lock() {
                    if g.len() < 4096 {
                        if !g.is_empty() {
                            g.push('\n');
                        }
                        g.push_str(&line);
                    }
                }
            }
        });
    }

    let mut transport = AcpTransport {
        stdin,
        stdout: BufReader::new(stdout).lines(),
        next_id: 0,
    };

    let mut result = TurnResult::default();
    let cwd_str = req.workspace_path.clone();

    // 1. ACP `initialize`
    let init_id = transport.next_rpc_id();
    let init_res = async {
        transport
            .send_json(&json!({
                "jsonrpc": "2.0",
                "id": init_id,
                "method": "initialize",
                "params": {
                    "protocolVersion": 1,
                    "clientCapabilities": {
                        "fs": { "readTextFile": false, "writeTextFile": false },
                        "terminal": false
                    },
                    "clientInfo": {
                        "name": "clankers-swarm",
                        "version": "0.1.0"
                    }
                }
            }))
            .await?;
        let resp = transport
            .read_until_response(
                init_id,
                Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
                &agent_id,
                &on_quota,
            )
            .await?;
        if let Some(err) = resp.get("error") {
            return Err(format!("ACP initialize error: {err}"));
        }
        Ok(resp)
    }
    .await;

    let init_resp = match init_res {
        Ok(r) => r,
        Err(e) => {
            finish_child(&mut child, pid, &req.member_name, &procs).await;
            result.error = Some(attach_stderr(e, &stderr_buf));
            if let Some(ref msg) = result.error {
                result.quota_exhausted = looks_like_quota_error(msg);
            }
            return result;
        }
    };

    // 2. Build filtered MCP server list from capabilities
    let mcp_caps = AcpMcpCapabilities::from_initialize_response(&init_resp);
    let mcp_servers = mcp
        .as_ref()
        .map(|reg| reg.acp_mcp_servers_for(&mcp_caps, &agent_id, Path::new(&cwd_str)))
        .unwrap_or_default();

    let caps = init_resp.pointer("/result/agentCapabilities");
    let supports_resume = caps
        .and_then(|c| {
            c.pointer("/sessionCapabilities/resume")
                .or_else(|| c.pointer("/session_capabilities/resume"))
        })
        .is_some();
    let supports_load = caps
        .and_then(|c| {
            c.get("loadSession")
                .or_else(|| c.get("load_session"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false)
        || caps
            .and_then(|c| {
                c.pointer("/sessionCapabilities/load")
                    .or_else(|| c.pointer("/session_capabilities/load"))
            })
            .is_some();
    let supports_fork = caps
        .and_then(|c| {
            c.pointer("/sessionCapabilities/fork")
                .or_else(|| c.pointer("/session_capabilities/fork"))
        })
        .is_some();

    // 3. Open session: fork -> resume -> load -> new
    let mut session_resp: Option<Value> = None;
    let mut fallback_sid: Option<String> = None;

    if let Some(ref existing_sid) = req.session_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        if req.fork_session && supports_fork {
            let fork_id = transport.next_rpc_id();
            if transport
                .send_json(&json!({
                    "jsonrpc": "2.0",
                    "id": fork_id,
                    "method": "session/fork",
                    "params": {
                        "sessionId": existing_sid,
                        "cwd": cwd_str,
                        "mcpServers": mcp_servers
                    }
                }))
                .await
                .is_ok()
            {
                if let Ok(resp) = transport
                    .read_until_response(
                        fork_id,
                        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
                        &agent_id,
                        &on_quota,
                    )
                    .await
                {
                    if resp.get("error").is_none() {
                        session_resp = Some(resp);
                    }
                }
            }
        }

        if session_resp.is_none() && supports_resume {
            let resume_id = transport.next_rpc_id();
            if transport
                .send_json(&json!({
                    "jsonrpc": "2.0",
                    "id": resume_id,
                    "method": "session/resume",
                    "params": {
                        "sessionId": existing_sid,
                        "cwd": cwd_str,
                        "mcpServers": mcp_servers
                    }
                }))
                .await
                .is_ok()
            {
                if let Ok(resp) = transport
                    .read_until_response(
                        resume_id,
                        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
                        &agent_id,
                        &on_quota,
                    )
                    .await
                {
                    if resp.get("error").is_none() {
                        fallback_sid = Some((*existing_sid).to_string());
                        session_resp = Some(resp);
                    }
                }
            }
        }

        if session_resp.is_none() && supports_load {
            let load_id = transport.next_rpc_id();
            if transport
                .send_json(&json!({
                    "jsonrpc": "2.0",
                    "id": load_id,
                    "method": "session/load",
                    "params": {
                        "sessionId": existing_sid,
                        "cwd": cwd_str,
                        "mcpServers": mcp_servers
                    }
                }))
                .await
                .is_ok()
            {
                if let Ok(resp) = transport
                    .read_until_response(
                        load_id,
                        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
                        &agent_id,
                        &on_quota,
                    )
                    .await
                {
                    if resp.get("error").is_none() {
                        fallback_sid = Some((*existing_sid).to_string());
                        session_resp = Some(resp);
                    }
                }
            }
        }
    }

    let session_resp = match session_resp {
        Some(r) => r,
        None => {
            let new_id = transport.next_rpc_id();
            let new_res = async {
                transport
                    .send_json(&json!({
                        "jsonrpc": "2.0",
                        "id": new_id,
                        "method": "session/new",
                        "params": {
                            "cwd": cwd_str,
                            "mcpServers": mcp_servers
                        }
                    }))
                    .await?;
                let resp = transport
                    .read_until_response(
                        new_id,
                        Duration::from_secs(HANDSHAKE_TIMEOUT_SECS),
                        &agent_id,
                        &on_quota,
                    )
                    .await?;
                if let Some(err) = resp.get("error") {
                    return Err(format!("ACP session/new error: {err}"));
                }
                Ok(resp)
            }
            .await;
            match new_res {
                Ok(r) => r,
                Err(e) => {
                    finish_child(&mut child, pid, &req.member_name, &procs).await;
                    result.error = Some(attach_stderr(e, &stderr_buf));
                    if let Some(ref msg) = result.error {
                        result.quota_exhausted = looks_like_quota_error(msg);
                    }
                    return result;
                }
            }
        }
    };

    let session_id = session_resp
        .pointer("/result/sessionId")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .or(fallback_sid)
        .unwrap_or_default();
    if session_id.is_empty() {
        finish_child(&mut child, pid, &req.member_name, &procs).await;
        result.error = Some("ACP session response missing sessionId".to_string());
        return result;
    }
    result.session_id = Some(session_id.clone());

    let (cfg_model, mut current_effort, supports_config_model, supports_config_effort) =
        extract_config_option_state(&session_resp);
    let mut current_model = session_resp
        .pointer("/result/models/currentModelId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or(cfg_model)
        .unwrap_or_default();
    let current_mode = session_resp
        .pointer("/result/modes/currentModeId")
        .and_then(Value::as_str)
        .unwrap_or("default");

    // 4. Bypass permissions for unattended swarm worker (agy uses --dangerously-skip-permissions at spawn)
    if agent_id != "agy" && current_mode != "bypassPermissions" {
        let mode_id = transport.next_rpc_id();
        if transport
            .send_json(&json!({
                "jsonrpc": "2.0",
                "id": mode_id,
                "method": "session/set_mode",
                "params": {
                    "sessionId": session_id,
                    "modeId": "bypassPermissions"
                }
            }))
            .await
            .is_ok()
        {
            let _ = transport
                .read_until_response(
                    mode_id,
                    Duration::from_secs(CONTROL_TIMEOUT_SECS),
                    &agent_id,
                    &on_quota,
                )
                .await;
        }
    }

    // 5. Apply requested model & effort
    if !desired_model.is_empty() && desired_model != current_model {
        let rpc_id = transport.next_rpc_id();
        let payload = if supports_config_model {
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "session/set_config_option",
                "params": {
                    "sessionId": session_id,
                    "configId": "model",
                    "value": desired_model
                }
            })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "session/set_model",
                "params": {
                    "sessionId": session_id,
                    "modelId": desired_model
                }
            })
        };
        if transport.send_json(&payload).await.is_ok() {
            if let Ok(resp) = transport
                .read_until_response(
                    rpc_id,
                    Duration::from_secs(CONTROL_TIMEOUT_SECS),
                    &agent_id,
                    &on_quota,
                )
                .await
            {
                let (_, updated_effort, _, _) = extract_config_option_state(&resp);
                if updated_effort.is_some() {
                    current_effort = updated_effort;
                }
            }
        }
        current_model = desired_model;
        let _ = current_model;
    }

    if let Some(ref eff) = desired_effort {
        if supports_config_effort && current_effort.as_deref() != Some(eff.as_str()) {
            let rpc_id = transport.next_rpc_id();
            if transport
                .send_json(&json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "method": "session/set_config_option",
                    "params": {
                        "sessionId": session_id,
                        "configId": "effort",
                        "value": eff
                    }
                }))
                .await
                .is_ok()
            {
                let _ = transport
                    .read_until_response(
                        rpc_id,
                        Duration::from_secs(CONTROL_TIMEOUT_SECS),
                        &agent_id,
                        &on_quota,
                    )
                    .await;
            }
        }
    }

    // 6. Send `session/prompt`
    let prompt_rpc_id = transport.next_rpc_id();
    if let Err(e) = transport
        .send_json(&json!({
            "jsonrpc": "2.0",
            "id": prompt_rpc_id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [
                    {
                        "type": "text",
                        "text": req.prompt
                    }
                ]
            }
        }))
        .await
    {
        finish_child(&mut child, pid, &req.member_name, &procs).await;
        result.error = Some(attach_stderr(e, &stderr_buf));
        return result;
    }

    // 7. Stream updates until final prompt response or cancellation
    let mut cancelled = false;
    let mut cancel_deadline: Option<tokio::time::Instant> = None;

    loop {
        let next_line = if cancelled {
            let deadline = cancel_deadline.unwrap_or_else(|| {
                tokio::time::Instant::now() + Duration::from_secs(CANCEL_GRACE_SECS)
            });
            match tokio::time::timeout_at(deadline, transport.stdout.next_line()).await {
                Ok(r) => r,
                Err(_) => break,
            }
        } else {
            tokio::select! {
                _ = &mut cancel_rx => {
                    cancelled = true;
                    cancel_deadline = Some(
                        tokio::time::Instant::now() + Duration::from_secs(CANCEL_GRACE_SECS)
                    );
                    let _ = transport
                        .send_json(&json!({
                            "jsonrpc": "2.0",
                            "method": "session/cancel",
                            "params": { "sessionId": session_id }
                        }))
                        .await;
                    continue;
                }
                res = transport.stdout.next_line() => res,
            }
        };

        let line = match next_line {
            Ok(Some(l)) => l,
            Ok(None) => {
                if !cancelled && result.error.is_none() {
                    result.error = Some(attach_stderr(
                        "ACP worker exited before completing prompt".to_string(),
                        &stderr_buf,
                    ));
                }
                break;
            }
            Err(e) => {
                if !cancelled && result.error.is_none() {
                    result.error = Some(attach_stderr(
                        format!("Failed reading ACP worker output: {e}"),
                        &stderr_buf,
                    ));
                }
                break;
            }
        };

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };

        // Final prompt response
        if msg.get("id").and_then(Value::as_u64) == Some(prompt_rpc_id)
            && msg.get("method").is_none()
        {
            if let Some(err) = msg.get("error") {
                if !cancelled {
                    let emsg = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("ACP session/prompt error")
                        .to_string();
                    if looks_like_quota_error(&emsg) {
                        result.quota_exhausted = true;
                    }
                    result.error = Some(emsg);
                }
            } else if let Some(res_obj) = msg.get("result") {
                if let Some(usage_obj) = res_obj.get("usage") {
                    apply_usage_from_obj(usage_obj, &mut result.usage);
                }
                if let Some(turn_usage) = res_obj.pointer("/_meta/antigravity/turnUsage") {
                    apply_usage_from_obj(turn_usage, &mut result.usage);
                }
                result.usage.turns = result.usage.turns.max(1);
            }
            break;
        }

        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").unwrap_or(&Value::Null);

        match method {
            "session/update" => {
                let update = params.get("update").unwrap_or(params);
                let kind = update
                    .get("sessionUpdate")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                match kind {
                    "agent_message_chunk" => {
                        if let Some(text) = extract_content_text(update) {
                            if !text.is_empty() {
                                result.response_text.push_str(&text);
                                let first = text.lines().next().unwrap_or("").trim();
                                if !first.is_empty() {
                                    on_activity(make_activity("responding", first));
                                }
                            }
                        }
                    }
                    "agent_thought_chunk" => {
                        on_activity(make_activity("thinking", "Reasoning..."));
                    }
                    "tool_call" | "tool_call_update" => {
                        let title = update
                            .get("title")
                            .or_else(|| update.get("kind"))
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .trim();
                        if !title.is_empty() {
                            on_activity(make_activity("tool", title));
                        }
                    }
                    "usage_update" => {
                        apply_usage_from_obj(update, &mut result.usage);
                        if agent_id == "claude" {
                            if let Some(rl) = update.pointer("/_meta/_claude/rateLimit") {
                                if let Some(parsed) = integrations::parse_claude_rate_limit_info(rl)
                                {
                                    if let Some(note) =
                                        emit_low_claude_quota_warning(&parsed, &on_quota)
                                    {
                                        result.rate_limit_note = Some(note);
                                    }
                                    tokio::spawn(async move {
                                        integrations::record_claude_usage(parsed).await;
                                    });
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            "quota/status_update" => {
                if agent_id == "claude" {
                    handle_claude_acp_quota(params, &on_quota);
                }
            }
            "session/request_permission" => {
                if let Some(req_id) = msg.get("id").cloned() {
                    let _ = transport.auto_approve_permission(req_id, params).await;
                }
            }
            _ => {}
        }
    }

    if cancelled && result.error.is_none() {
        result.error = Some("cancelled".to_string());
    }

    // Close stdin so well-behaved ACP server exits cleanly, then reap process group
    drop(transport);
    finish_child(&mut child, pid, &req.member_name, &procs).await;

    if let Some(ref err) = result.error {
        if looks_like_quota_error(err) {
            result.quota_exhausted = true;
        }
    }

    result
}

fn attach_stderr(msg: String, stderr_buf: &Arc<StdMutex<String>>) -> String {
    if let Ok(g) = stderr_buf.lock() {
        let trimmed = g.trim();
        if !trimmed.is_empty() && !msg.contains(trimmed) {
            return format!("{msg}: {trimmed}");
        }
    }
    msg
}

async fn finish_child(
    child: &mut tokio::process::Child,
    pid: i32,
    member_name: &str,
    procs: &RunningProcesses,
) {
    let exited = tokio::time::timeout(Duration::from_millis(500), child.wait())
        .await
        .ok()
        .and_then(|r| r.ok())
        .is_some();
    if !exited {
        kill_pgid(pid);
        let _ = tokio::time::timeout(Duration::from_millis(500), child.wait()).await;
    }
    procs.unregister(member_name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_registry::UpsertMcpServerReq;

    #[test]
    fn test_resolve_target_model_and_effort() {
        let (m, e) = resolve_target_model_and_effort(BackendKind::Claude, "claude:opus-high", None);
        assert_eq!(m, "opus");
        assert_eq!(e.as_deref(), Some("high"));

        let (m2, e2) =
            resolve_target_model_and_effort(BackendKind::Agy, "agy:gemini-4-neon", Some("high"));
        assert_eq!(m2, "gemini-4-neon-high");
        assert_eq!(e2.as_deref(), Some("high"));
    }

    #[tokio::test]
    async fn test_swarm_acp_turn_passes_mcp_and_resumes_and_forks() {
        let Some(mock_bin) = agent_registry::resolve_mock_acp_binary() else {
            // Mock binary may not be built yet when running `cargo test --lib` directly without build;
            // e2e tests also exercise this after building all binaries.
            return;
        };

        let mcp = McpRegistry::open_in_temp().unwrap();
        mcp.upsert(UpsertMcpServerReq {
            id: "test-tools".into(),
            name: "Test Tools".into(),
            description: String::new(),
            transport: "stdio".into(),
            command: "/bin/echo".into(),
            args: vec!["hello".into()],
            env: HashMap::new(),
            url: String::new(),
            headers: HashMap::new(),
            enabled: true,
        })
        .unwrap();

        let cwd = std::env::temp_dir().to_string_lossy().to_string();
        let procs = RunningProcesses::default();
        let (_tx, rx) = oneshot::channel();
        let on_act: ActivityCallback = Arc::new(|_| {});
        let on_quota: QuotaCallback = Arc::new(|_, _| {});

        // Turn 1: fresh session with MCP server
        let req1 = TurnRequest {
            swarm_id: "sw-test".into(),
            clankers_api_url: "http://127.0.0.1:47821".into(),
            session_token: None,
            member_name: "worker-1".into(),
            backend: BackendKind::Agy,
            model: "agy:mock-default".into(),
            effort: None,
            workspace_path: cwd.clone(),
            session_id: None,
            fork_session: false,
            prompt: "echo-mcp".into(),
        };

        let res1 = run_acp_turn_with_command(
            mock_bin.clone(),
            vec![],
            HashMap::new(),
            "agy".into(),
            req1,
            procs.clone(),
            rx,
            on_act.clone(),
            on_quota.clone(),
            Some(mcp.clone()),
        )
        .await;
        assert!(res1.error.is_none(), "unexpected error: {:?}", res1.error);
        let sid1 = res1.session_id.expect("session_id should be returned");
        assert!(
            res1.response_text.contains("test-tools"),
            "expected MCP server in ACP session/new, got: {}",
            res1.response_text
        );
        assert_eq!(res1.usage.input_tokens, 10);
        assert_eq!(res1.usage.output_tokens, 5);

        // Turn 2: fork session
        let (_tx2, rx2) = oneshot::channel();
        let req2 = TurnRequest {
            swarm_id: "sw-test".into(),
            clankers_api_url: "http://127.0.0.1:47821".into(),
            session_token: None,
            member_name: "worker-2".into(),
            backend: BackendKind::Claude,
            model: "claude:mock-fast".into(),
            effort: None,
            workspace_path: cwd,
            session_id: Some(sid1.clone()),
            fork_session: true,
            prompt: "echo-mcp".into(),
        };
        let res2 = run_acp_turn_with_command(
            mock_bin,
            vec![],
            HashMap::new(),
            "claude".into(),
            req2,
            procs,
            rx2,
            on_act,
            on_quota,
            Some(mcp),
        )
        .await;
        assert!(res2.error.is_none(), "unexpected error: {:?}", res2.error);
        let sid2 = res2.session_id.expect("forked session_id");
        assert!(
            sid2.starts_with(&format!("{sid1}-fork-")),
            "expected forked session id, got: {sid2}"
        );
        assert!(res2.response_text.contains("test-tools"));
    }
}
