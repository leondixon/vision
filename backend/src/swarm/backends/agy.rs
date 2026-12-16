use crate::swarm::backends::{
    build_worker_envs, looks_like_quota_error, make_activity, spawn_streaming_command,
    which_exists, ActivityCallback, QuotaCallback, RunningProcesses, TurnRequest, TurnResult,
};
use crate::swarm::types::{BackendKind, ModelFamily, ModelInfo, QuotaPoolStatus};
use serde_json::Value;
use std::process::Command;
use tokio::sync::oneshot;

#[allow(dead_code)]
pub async fn run_agy_turn(
    req: TurnRequest,
    procs: RunningProcesses,
    cancel_rx: oneshot::Receiver<()>,
    on_activity: ActivityCallback,
    _on_quota: QuotaCallback,
) -> TurnResult {
    let model = req.model.strip_prefix("agy:").unwrap_or(&req.model).to_string();

    let mut args = vec![
        "-p".to_string(),
        req.prompt.clone(),
        "--model".to_string(),
        model.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--dangerously-skip-permissions".to_string(),
    ];

    if let Some(ref eff) = req.effort {
        if !model.ends_with(&format!("-{}", eff)) {
            args.push("--effort".to_string());
            args.push(eff.clone());
        }
    }

    if let Some(ref cid) = req.session_id {
        args.push("--resume".to_string());
        args.push(cid.clone());
    }

    on_activity(make_activity(
        "thinking",
        &format!("Antigravity ({}) starting turn", model),
    ));

    let mut result = TurnResult::default();
    let envs = build_worker_envs(&req);

    let exec_res = spawn_streaming_command(
        "agy",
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
            if let Some(cid) = v
                .get("conversation_id")
                .or_else(|| v.pointer("/result/conversation_id"))
                .or_else(|| v.pointer("/step_update/conversation_id"))
                .and_then(|s| s.as_str())
            {
                result.session_id = Some(cid.to_string());
            }

            let ev = v.get("event").and_then(|s| s.as_str()).unwrap_or("");
            match ev {
                "step_update" => {
                    if let Some(su) = v.get("step_update") {
                        let stype = su.get("step_type").and_then(|s| s.as_str()).unwrap_or("step");
                        let detail = su
                            .get("tool_name")
                            .or_else(|| su.get("summary"))
                            .or_else(|| su.get("text_delta"))
                            .and_then(|s| s.as_str())
                            .unwrap_or(stype)
                            .trim();
                        if !detail.is_empty() && stype != "user_input" {
                            on_activity(make_activity(stype, detail));
                        }
                    }
                }
                "result" => {
                    if let Some(res) = v.get("result") {
                        if let Some(txt) = res.get("response").and_then(|s| s.as_str()) {
                            result.response_text = txt.to_string();
                        }
                        let status = res
                            .get("status")
                            .and_then(|s| s.as_str())
                            .unwrap_or("SUCCESS");
                        if status != "SUCCESS" {
                            let err = res
                                .get("error")
                                .and_then(|s| s.as_str())
                                .unwrap_or(status)
                                .to_string();
                            if looks_like_quota_error(&err) {
                                result.quota_exhausted = true;
                            }
                            result.error = Some(err);
                        }
                        if let Some(u) = res.get("usage") {
                            result.usage.input_tokens =
                                u.get("input_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                            result.usage.output_tokens =
                                u.get("output_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                            result.usage.cache_read_tokens = u
                                .get("cache_read_tokens")
                                .and_then(|x| x.as_u64())
                                .unwrap_or(0);
                            result.usage.thinking_tokens = u
                                .get("thinking_tokens")
                                .and_then(|x| x.as_u64())
                                .unwrap_or(0);
                        }
                        result.usage.turns =
                            res.get("num_turns").and_then(|x| x.as_u64()).unwrap_or(1);
                    }
                }
                "error" => {
                    let err = v
                        .get("error")
                        .and_then(|s| s.as_str())
                        .unwrap_or("agy stream error")
                        .to_string();
                    if looks_like_quota_error(&err) {
                        result.quota_exhausted = true;
                    }
                    result.error = Some(err);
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
                    format!("agy exited with code {}", code)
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

pub async fn discover_agy_models_and_usage(all: bool) -> (Vec<ModelInfo>, Vec<QuotaPoolStatus>) {
    if !which_exists("agy") {
        return (Vec::new(), Vec::new());
    }

    let usage_out = tokio::task::spawn_blocking(|| Command::new("agy").arg("usage").output().ok())
        .await
        .ok()
        .flatten();

    let models_out =
        tokio::task::spawn_blocking(|| Command::new("agy").arg("models").output().ok())
            .await
            .ok()
            .flatten();

    let pools = usage_out
        .as_ref()
        .map(|o| parse_agy_usage(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();

    let gemini_pool = pools.iter().find(|p| p.pool == "agy-gemini");
    let claude_pool = pools.iter().find(|p| p.pool == "agy-claude");

    let mut models = Vec::new();
    if let Some(o) = models_out {
        let text = String::from_utf8_lossy(&o.stdout);
        for raw_line in text.lines() {
            let line = raw_line.rsplit('\r').next().unwrap_or(raw_line).trim();
            if line.is_empty() || line.starts_with("Fetching") {
                continue;
            }
            let mut parts = line.splitn(2, char::is_whitespace);
            let Some(id) = parts.next() else { continue };
            let display = parts.next().unwrap_or(id).trim();
            if !id.starts_with("gemini-") && !id.starts_with("claude-") {
                continue;
            }
            let family = ModelFamily::from_model(id, BackendKind::Agy);
            let is_claude = family == ModelFamily::Claude;
            if !all && (id.ends_with("-low") || id.ends_with("-argon") || is_claude) {
                continue;
            }
            let pool = if is_claude { "agy-claude" } else { "agy-gemini" };
            let pstatus = if is_claude { claude_pool } else { gemini_pool };
            let qualified_id = if is_claude {
                format!("agy:{}", id)
            } else {
                id.to_string()
            };
            models.push(ModelInfo {
                id: qualified_id,
                display_name: format!("{} (Antigravity)", display),
                backend: BackendKind::Agy,
                family,
                effort: None,
                pool: pool.to_string(),
                quota_remaining: pstatus.and_then(|p| p.five_hour_remaining.clone()),
                quota_resets: pstatus.and_then(|p| p.five_hour_resets.clone()),
                available: !pstatus.map(|p| p.exhausted).unwrap_or(false),
                notes: if is_claude {
                    Some("Antigravity Claude pool (overflow for Claude subscription)".to_string())
                } else {
                    None
                },
            });
        }
    }

    (models, pools)
}

fn parse_agy_usage(raw: &str) -> Vec<QuotaPoolStatus> {
    let mut gemini = QuotaPoolStatus {
        pool: "agy-gemini".to_string(),
        backend: BackendKind::Agy,
        five_hour_remaining: None,
        five_hour_resets: None,
        weekly_remaining: None,
        weekly_resets: None,
        exhausted: false,
    };
    let mut claude = QuotaPoolStatus {
        pool: "agy-claude".to_string(),
        backend: BackendKind::Agy,
        five_hour_remaining: None,
        five_hour_resets: None,
        weekly_remaining: None,
        weekly_resets: None,
        exhausted: false,
    };

    for raw_line in raw.lines() {
        let line = raw_line.rsplit('\r').next().unwrap_or(raw_line).trim();
        let target = if line.starts_with("Gemini Models") {
            &mut gemini
        } else if line.starts_with("Claude and GPT models") {
            &mut claude
        } else {
            continue;
        };

        let is_weekly = line.contains("Weekly Limit Remaining");
        let is_five = line.contains("Five Hour Limit Remaining");
        if !is_weekly && !is_five {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if let Some(pct_idx) = tokens.iter().position(|t| t.ends_with('%')) {
            let pct = tokens[pct_idx].to_string();
            let reset = if pct_idx + 1 < tokens.len() {
                Some(tokens[pct_idx + 1..].join(" "))
            } else {
                None
            };
            if pct == "0%" {
                target.exhausted = true;
            }
            if is_five {
                target.five_hour_remaining = Some(pct);
                target.five_hour_resets = reset;
            } else {
                target.weekly_remaining = Some(pct);
                target.weekly_resets = reset;
            }
        }
    }

    vec![gemini, claude]
}
