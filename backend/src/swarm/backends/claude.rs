use crate::swarm::backends::{
    build_worker_envs, looks_like_quota_error, make_activity, spawn_streaming_command,
    ActivityCallback, QuotaCallback, RunningProcesses, TurnRequest, TurnResult,
};
use serde_json::Value;
use tokio::sync::oneshot;

pub fn normalize_claude_model_and_effort(
    model: &str,
    explicit_effort: Option<&str>,
) -> (String, Option<String>) {
    let trimmed = model.strip_prefix("claude:").unwrap_or(model);
    for suffix in ["-xhigh", "-high", "-medium", "-low", "-max"] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            let eff = explicit_effort
                .map(|s| s.to_string())
                .unwrap_or_else(|| suffix.trim_start_matches('-').to_string());
            return (base.to_string(), Some(eff));
        }
    }
    (trimmed.to_string(), explicit_effort.map(|s| s.to_string()))
}

#[allow(dead_code)]
pub async fn run_claude_turn(
    req: TurnRequest,
    procs: RunningProcesses,
    cancel_rx: oneshot::Receiver<()>,
    on_activity: ActivityCallback,
    on_quota: QuotaCallback,
) -> TurnResult {
    let (model, effort) = normalize_claude_model_and_effort(&req.model, req.effort.as_deref());

    let mut args = vec![
        "-p".to_string(),
        req.prompt.clone(),
        "--model".to_string(),
        model.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--permission-mode".to_string(),
        "bypassPermissions".to_string(),
    ];

    if let Some(ref eff) = effort {
        args.push("--effort".to_string());
        args.push(eff.clone());
    }

    if let Some(ref sid) = req.session_id {
        args.push("--resume".to_string());
        args.push(sid.clone());
        if req.fork_session {
            args.push("--fork-session".to_string());
        }
    }

    on_activity(make_activity(
        "thinking",
        &format!("Claude ({}) starting turn", model),
    ));

    let mut result = TurnResult::default();
    let envs = build_worker_envs(&req);

    let exec_res = spawn_streaming_command(
        "claude",
        &args,
        &req.workspace_path,
        &envs,
        &req.member_name,
        procs,
        cancel_rx,
        |line| {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                return;
            };
            if let Some(sid) = v.get("session_id").and_then(|s| s.as_str()) {
                result.session_id = Some(sid.to_string());
            }

            let ev_type = v.get("type").and_then(|s| s.as_str()).unwrap_or("");
            match ev_type {
                "assistant" => {
                    if let Some(contents) = v.pointer("/message/content").and_then(|c| c.as_array())
                    {
                        for block in contents {
                            match block.get("type").and_then(|t| t.as_str()) {
                                Some("tool_use") => {
                                    let tool = block
                                        .get("name")
                                        .and_then(|n| n.as_str())
                                        .unwrap_or("tool");
                                    if !is_internal_scheduler_tool(tool) {
                                        let detail = summarize_tool_input(tool, block.get("input"));
                                        on_activity(make_activity("tool", &detail));
                                    }
                                }
                                Some("thinking") => {
                                    on_activity(make_activity("thinking", "Reasoning..."));
                                }
                                Some("text") => {
                                    if let Some(txt) = block.get("text").and_then(|t| t.as_str()) {
                                        let first = txt.lines().next().unwrap_or("").trim();
                                        if !first.is_empty() {
                                            on_activity(make_activity("responding", first));
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                "rate_limit_event" => {
                    if let Some(info) = v.get("rate_limit_info") {
                        if let Some(parsed) =
                            crate::integrations::parse_claude_rate_limit_info(info)
                        {
                            tokio::spawn(async move {
                                crate::integrations::record_claude_usage(parsed).await;
                            });
                        }
                    }
                    if let Some(five_h) = v.pointer("/rate_limit_info/unifiedWindows/five_hour") {
                        let util = five_h
                            .get("utilization")
                            .and_then(|u| u.as_f64())
                            .unwrap_or(0.0);
                        let status = five_h
                            .get("status")
                            .and_then(|s| s.as_str())
                            .unwrap_or("allowed");
                        let rem_pct = ((1.0 - util) * 100.0).round().clamp(0.0, 100.0);
                        if status != "allowed" || rem_pct <= 15.0 {
                            let note = format!(
                                "Claude subscription 5h remaining ~{:.0}% (status={})",
                                rem_pct, status
                            );
                            result.rate_limit_note = Some(note.clone());
                            on_quota("claude-subscription".to_string(), note);
                        }
                    }
                }
                "result" => {
                    if let Some(txt) = v.get("result").and_then(|r| r.as_str()) {
                        result.response_text = txt.to_string();
                    }
                    let is_error = v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false);
                    if is_error {
                        let msg = if result.response_text.is_empty() {
                            "claude returned error".to_string()
                        } else {
                            result.response_text.clone()
                        };
                        if looks_like_quota_error(&msg) {
                            result.quota_exhausted = true;
                        }
                        result.error = Some(msg);
                    }
                    if let Some(cost) = v.get("total_cost_usd").and_then(|c| c.as_f64()) {
                        result.usage.cost_usd = cost;
                    }
                    if let Some(u) = v.get("usage") {
                        result.usage.input_tokens =
                            u.get("input_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                        result.usage.output_tokens =
                            u.get("output_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                        result.usage.cache_read_tokens = u
                            .get("cache_read_input_tokens")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0);
                        result.usage.thinking_tokens = u
                            .pointer("/output_tokens_details/thinking_tokens")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0);
                    }
                    result.usage.turns = v.get("num_turns").and_then(|x| x.as_u64()).unwrap_or(1);
                }
                _ => {}
            }
        },
    )
    .await;

    match exec_res {
        Ok((code, stderr)) => {
            if code != 0 && result.error.is_none() {
                let err = if !stderr.trim().is_empty() {
                    stderr.trim().to_string()
                } else {
                    format!("claude exited with code {}", code)
                };
                if looks_like_quota_error(&err) {
                    result.quota_exhausted = true;
                }
                result.error = Some(err);
            }
        }
        Err(e) => {
            result.error = Some(e);
        }
    }

    result
}

fn is_internal_scheduler_tool(tool: &str) -> bool {
    matches!(
        tool.trim().to_ascii_lowercase().as_str(),
        "schedule"
            | "manage_task"
            | "schedulewakeup"
            | "schedule_wakeup"
            | "croncreate"
            | "cron_create"
            | "cronlist"
            | "cron_list"
            | "crondelete"
            | "cron_delete"
            | "taskoutput"
            | "task_output"
    )
}

fn summarize_tool_input(tool: &str, input: Option<&Value>) -> String {
    let Some(inp) = input else {
        return tool.to_string();
    };
    if let Some(cmd) = inp.get("command").and_then(|s| s.as_str()) {
        return format!("{}: {}", tool, cmd.lines().next().unwrap_or(""));
    }
    if let Some(path) = inp
        .get("file_path")
        .or_else(|| inp.get("path"))
        .and_then(|s| s.as_str())
    {
        return format!("{}: {}", tool, path);
    }
    if let Some(pattern) = inp.get("pattern").and_then(|s| s.as_str()) {
        return format!("{}: {}", tool, pattern);
    }
    tool.to_string()
}
