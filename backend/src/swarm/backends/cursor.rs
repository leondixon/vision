use crate::swarm::backends::{
    build_worker_envs, looks_like_quota_error, make_activity, spawn_streaming_command,
    ActivityCallback, QuotaCallback, RunningProcesses, TurnRequest, TurnResult,
};
use serde_json::Value;
use tokio::sync::oneshot;

pub async fn run_cursor_turn(
    req: TurnRequest,
    procs: RunningProcesses,
    cancel_rx: oneshot::Receiver<()>,
    on_activity: ActivityCallback,
    _on_quota: QuotaCallback,
) -> TurnResult {
    let model = req
        .model
        .strip_prefix("cursor:")
        .unwrap_or(&req.model)
        .to_string();

    let mut args = vec![
        "-p".to_string(),
        req.prompt.clone(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--yolo".to_string(),
        "--trust".to_string(),
        "--workspace".to_string(),
        req.workspace_path.clone(),
    ];

    if !model.is_empty() && model != "auto" {
        args.push("--model".to_string());
        args.push(model.clone());
    }

    if let Some(ref sid) = req.session_id {
        args.push("--resume".to_string());
        args.push(sid.clone());
    }

    on_activity(make_activity(
        "thinking",
        &format!("Cursor agent ({}) starting turn", model),
    ));

    let mut result = TurnResult::default();
    let envs = build_worker_envs(&req);

    let exec_res = spawn_streaming_command(
        "agent",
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
            if let Some(sid) = v
                .get("session_id")
                .or_else(|| v.get("chat_id"))
                .and_then(|s| s.as_str())
            {
                result.session_id = Some(sid.to_string());
            }
            if let Some(txt) = v.get("result").and_then(|s| s.as_str()) {
                result.response_text = txt.to_string();
            } else if let Some(txt) = v.pointer("/message/content/0/text").and_then(|s| s.as_str())
            {
                on_activity(make_activity("responding", txt));
            }
        },
    )
    .await;

    match exec_res {
        Ok((code, stderr)) => {
            result.usage.turns = 1;
            if code != 0 && result.error.is_none() {
                let err = if !stderr.trim().is_empty() {
                    stderr.trim().to_string()
                } else {
                    format!("agent exited with code {}", code)
                };
                if looks_like_quota_error(&err) {
                    result.quota_exhausted = true;
                }
                result.error = Some(err);
            }
        }
        Err(e) => result.error = Some(e),
    }

    result
}
