use crate::swarm::backends::{make_activity, ActivityCallback, TurnRequest, TurnResult};
use crate::swarm::types::TokenUsage;
use tokio::time::{sleep, Duration};

pub async fn run_mock_turn(req: TurnRequest, on_activity: ActivityCallback) -> TurnResult {
    on_activity(make_activity("tool", "Reading workspace files"));
    sleep(Duration::from_millis(60)).await;

    if req.model.contains("quota") {
        return TurnResult {
            session_id: req
                .session_id
                .or_else(|| Some(format!("mock-{}", req.member_name))),
            response_text: String::new(),
            usage: TokenUsage {
                turns: 1,
                ..Default::default()
            },
            quota_exhausted: true,
            error: Some("mock quota exhausted (429 rate limit)".to_string()),
            rate_limit_note: None,
        };
    }

    on_activity(make_activity("responding", "Posting result to board"));

    let reply = format!(
        "@coordinator [done] Mock clanker '{}' completed turn on model '{}' in {}.",
        req.member_name, req.model, req.workspace_path
    );

    let client = reqwest::Client::new();
    let mut builder = client
        .post(format!(
            "{}/api/swarms/{}/board",
            req.clankers_api_url, req.swarm_id
        ))
        .json(&serde_json::json!({
            "author": req.member_name,
            "text": reply,
        }));
    if let Some(ref tok) = req.session_token {
        builder = builder.bearer_auth(tok);
    }
    let _ = builder.send().await;

    TurnResult {
        session_id: req
            .session_id
            .or_else(|| Some(format!("mock-{}", req.member_name))),
        response_text: reply,
        usage: TokenUsage {
            input_tokens: 120,
            output_tokens: 48,
            cache_read_tokens: 0,
            thinking_tokens: 12,
            cost_usd: 0.0,
            turns: 1,
        },
        quota_exhausted: false,
        error: None,
        rate_limit_note: None,
    }
}
