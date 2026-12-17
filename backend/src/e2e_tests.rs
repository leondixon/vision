use crate::acp_manager::{AcpStreamEvent, AcpTurnRequest};
use crate::agent_registry::{self, AgentRegistry};
use crate::build_app;
use crate::db::Database;
use crate::models::{
    ActiveStreamSnapshot, AppSettings, AttachedContextItem, ChatMessage, CreateChatReq,
    CreateProjectReq, PermissionDecisionReq,
};
use crate::routes::AppState;
use crate::ws::ServerEvent;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};

async fn spawn_test_server(auth_token: &str) -> (SocketAddr, AppState, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let db = Database::open_in_memory().unwrap();
    let agents = AgentRegistry::open_in_temp().unwrap();
    let state = AppState::new(db, agents, addr.port());
    let app = build_app(state.clone(), Arc::new(auth_token.to_string()));
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, state, handle)
}

async fn spawn_test_server_with_external_stub(
    auth_token: &str,
) -> (
    SocketAddr,
    AppState,
    tokio::task::JoinHandle<()>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let db = Database::open_in_memory().unwrap();
    let mut settings = db.get_settings().unwrap();
    settings.linear_api_key = "lin_test_key".into();
    settings.slack_bot_token = "xoxb-test-token".into();
    db.save_settings(&settings).unwrap();
    let agents = AgentRegistry::open_in_temp().unwrap();
    let (ext, stub_handle) = crate::external_integrations::test_stub::spawn_external_api_stub().await;
    let mut state = AppState::new(db, agents, addr.port());
    state.external = ext;
    let app = build_app(state.clone(), Arc::new(auth_token.to_string()));
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, state, handle, stub_handle)
}

fn clankers_cli_bin() -> PathBuf {
    let dir = agent_registry::resolve_clankers_cli_dir()
        .expect("resolve_clankers_cli_dir should find target/debug");
    let bin = dir.join("clankers");
    assert!(
        bin.is_file(),
        "Expected compiled `clankers` binary at {} — run `cargo build --bins` first",
        bin.display()
    );
    bin
}

fn mock_user_message(id: &str, chat_id: &str, content: &str) -> ChatMessage {
    ChatMessage {
        id: id.into(),
        chat_id: chat_id.into(),
        role: "user".into(),
        content: content.into(),
        model: None,
        attachments: vec![],
        thoughts: vec![],
        tool_calls: vec![],
        plan: vec![],
        context_items: vec![],
        created_at: chrono::Utc::now().to_rfc3339(),
    }
}

// ============================================================================
// 1. ACP Lifecycle: streaming thoughts, tool calls, interactive permissions,
//    session reuse, and env credential stripping
// ============================================================================

#[tokio::test]
async fn test_acp_lifecycle_thoughts_tools_permissions_reuse_and_env_stripping() {
    let (_addr, state, server_handle) = spawn_test_server("").await;

    // Ensure raw keys exist in parent env to prove AcpSessionManager strips them
    std::env::set_var("LINEAR_API_KEY", "lin_secret_should_be_stripped");
    std::env::set_var("SLACK_BOT_TOKEN", "xoxb-secret-should-be-stripped");
    std::env::set_var("MOCK_ACP_FAST", "1");

    let cwd = std::env::temp_dir();
    let cwd_str = cwd.to_string_lossy().to_string();
    let settings = AppSettings {
        execution_mode: "Ask every time".into(),
        antigravity_working_dir: cwd_str.clone(),
        ..Default::default()
    };

    let chat_id = "chat-acp-e2e".to_string();

    // Turn 1: envcheck + permission approve (allow_once)
    let (tx1, mut rx1) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx1, cancel_rx1) = oneshot::channel::<()>();
    let mgr1 = state.acp_manager.clone();
    let req1 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![mock_user_message(
            "m1",
            &chat_id,
            "Please run envcheck with permission",
        )],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    let turn1_handle = tokio::spawn(async move { mgr1.stream_turn(req1, tx1, cancel_rx1).await });

    // Wait for interactive permission request and approve it with allow_once
    let perm_id = loop {
        let pending = state.acp_manager.list_pending_permissions().await;
        if let Some(p) = pending.first() {
            assert_eq!(p.chat_id, chat_id);
            assert_eq!(p.agent_id, "mock");
            assert!(p.options.iter().any(|o| o.option_id == "allow_once"));
            break p.id.clone();
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    };
    state
        .acp_manager
        .resolve_permission(
            &perm_id,
            PermissionDecisionReq {
                outcome: "selected".into(),
                option_id: Some("allow_once".into()),
            },
        )
        .await
        .unwrap();

    let mut deltas1 = String::new();
    let mut thoughts1 = Vec::new();
    let mut tools1 = Vec::new();
    let mut plans1 = Vec::new();
    let mut usages1 = Vec::new();
    while let Some(ev) = rx1.recv().await {
        match ev {
            AcpStreamEvent::Delta(t) => deltas1.push_str(&t),
            AcpStreamEvent::Thought(t) => thoughts1.push(t),
            AcpStreamEvent::ToolCall(tc) => tools1.push(tc),
            AcpStreamEvent::Plan(entries) => plans1.push(entries),
            AcpStreamEvent::Usage(u) => usages1.push(u),
            AcpStreamEvent::Error(e) => panic!("unexpected stream error: {e}"),
        }
    }
    turn1_handle.await.unwrap().unwrap();

    assert!(!thoughts1.is_empty(), "expected agent_thought_chunk events");
    assert!(!plans1.is_empty(), "expected ACP plan updates");
    assert!(!usages1.is_empty(), "expected ACP usage_update events");
    assert!(usages1.last().unwrap().used > 0);
    assert_eq!(usages1.last().unwrap().size, 200_000);
    assert!(
        plans1
            .last()
            .unwrap()
            .iter()
            .all(|e| e.status == "completed"),
        "expected final mock ACP plan entries to be completed"
    );
    assert!(
        tools1.iter().any(|t| t.status == "completed"),
        "expected completed tool calls"
    );
    assert!(
        deltas1.contains("Permission decision: `selected:allow_once`"),
        "expected allow_once decision in output, got: {deltas1}"
    );
    assert!(
        deltas1.contains(
            "Env check: session_token=true, api_url=true, linear_stripped=true, slack_stripped=true"
        ),
        "expected credentials stripped & session token injected, got: {deltas1}"
    );

    let sid_after_turn1 = state
        .acp_manager
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("live ACP session should be cached after turn 1");

    // Turn 2: same session reused + permission DENY (reject_once)
    let (tx2, mut rx2) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx2, cancel_rx2) = oneshot::channel::<()>();
    let mgr2 = state.acp_manager.clone();
    let req2 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![
            mock_user_message("m1", &chat_id, "Please run envcheck with permission"),
            mock_user_message("m2", &chat_id, "Please run another permission action"),
        ],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    let turn2_handle = tokio::spawn(async move { mgr2.stream_turn(req2, tx2, cancel_rx2).await });

    let perm_id2 = loop {
        let pending = state.acp_manager.list_pending_permissions().await;
        if let Some(p) = pending.first() {
            break p.id.clone();
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    };
    state
        .acp_manager
        .resolve_permission(
            &perm_id2,
            PermissionDecisionReq {
                outcome: "selected".into(),
                option_id: Some("reject_once".into()),
            },
        )
        .await
        .unwrap();

    let mut deltas2 = String::new();
    let mut tools2 = Vec::new();
    while let Some(ev) = rx2.recv().await {
        match ev {
            AcpStreamEvent::Delta(t) => deltas2.push_str(&t),
            AcpStreamEvent::ToolCall(tc) => tools2.push(tc),
            AcpStreamEvent::Error(e) => panic!("unexpected stream error: {e}"),
            _ => {}
        }
    }
    turn2_handle.await.unwrap().unwrap();

    assert!(
        deltas2.contains("Permission decision: `selected:reject_once`"),
        "expected reject_once in output, got: {deltas2}"
    );
    assert!(
        tools2.iter().any(|t| t.status == "failed"),
        "denied tool call should report failed status"
    );

    let sid_after_turn2 = state
        .acp_manager
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("live ACP session should still be cached");
    assert_eq!(
        sid_after_turn1, sid_after_turn2,
        "ACP sessionId should be reused across turns"
    );

    let evicted = state.acp_manager.evict_chat_sessions(&chat_id).await;
    assert_eq!(evicted, 1);
    server_handle.abort();
}

// ============================================================================
// 2. Thread Handoff & Git Diff
// ============================================================================

#[tokio::test]
async fn test_git_diff_and_thread_handoff_endpoints() {
    let (addr, state, server_handle) = spawn_test_server("ui-secret").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Create a temp git repo with a committed file and local edits
    let repo_dir =
        std::env::temp_dir().join(format!("clankers-handoff-repo-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&repo_dir).unwrap();
    let run_git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&repo_dir)
            .output()
            .unwrap()
    };
    assert!(run_git(&["init"]).status.success());
    run_git(&["config", "user.email", "test@clankers.local"]);
    run_git(&["config", "user.name", "Clankers Test"]);
    std::fs::write(repo_dir.join("app.rs"), "fn main() { println!(\"v1\"); }\n").unwrap();
    assert!(run_git(&["add", "."]).status.success());
    assert!(run_git(&["commit", "-m", "initial"]).status.success());
    std::fs::write(repo_dir.join("app.rs"), "fn main() { println!(\"v2\"); }\n").unwrap();

    let proj = state
        .db
        .create_project(CreateProjectReq {
            name: "HandoffRepo".into(),
            description: "Test repo".into(),
            path: Some(repo_dir.to_string_lossy().to_string()),
            color: "#1884fc".into(),
        })
        .unwrap();

    // Set execution_mode="Off" so any permission check triggered by attached ENG-101 text
    // ("permission prompts") exercises the auto-approve path cleanly without blocking.
    let mut settings = state.db.get_settings().unwrap();
    settings.execution_mode = "Off".into();
    state.db.save_settings(&settings).unwrap();

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Refactor parser".into()),
            model: Some("neon".into()),
            agent_id: Some("agy".into()),
            project_id: Some(proj.id.clone()),
            handoff_from_chat_id: None,
            ..Default::default()
        })
        .unwrap();
    state
        .db
        .create_message(&chat.id, "user", "Update app.rs to v2", None, vec![])
        .unwrap();
    state
        .db
        .create_message(
            &chat.id,
            "assistant",
            "Updated app.rs to print v2.",
            Some("neon"),
            vec![],
        )
        .unwrap();

    // GET /api/chats/{id}/diff
    let diff_resp: Value = client
        .get(format!("{base}/api/chats/{}/diff", chat.id))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(diff_resp["available"], true);
    assert_eq!(diff_resp["files"].as_array().unwrap().len(), 1);
    assert!(diff_resp["raw_diff"].as_str().unwrap().contains("v2"));

    // POST /api/chats/{id}/handoff/preview
    let preview: Value = client
        .post(format!("{base}/api/chats/{}/handoff/preview", chat.id))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(preview["source_chat_id"], chat.id);
    assert!(preview["summary"]
        .as_str()
        .unwrap()
        .contains("Refactor parser"));
    assert_eq!(preview["git_diff"]["available"], true);

    // POST /api/chats/{id}/handoff
    let handoff_resp = client
        .post(format!("{base}/api/chats/{}/handoff", chat.id))
        .bearer_auth("ui-secret")
        .json(&json!({
            "target_agent_id": "mock",
            "instructions": "Write unit tests for v2.",
            "include_git_diff": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(handoff_resp.status(), 201);
    let body: Value = handoff_resp.json().await.unwrap();
    assert_eq!(body["chat"]["agent_id"], "mock");
    assert_eq!(body["chat"]["project_id"], proj.id);
    assert_eq!(body["chat"]["handoff_from_chat_id"], chat.id);
    let prompt = body["initial_prompt"].as_str().unwrap();
    assert!(prompt.contains("Refactor parser"));
    assert!(prompt.contains("Write unit tests for v2."));
    assert!(prompt.contains("app.rs"));

    let _ = std::fs::remove_dir_all(&repo_dir);
    server_handle.abort();
}

// ============================================================================
// 3. Linear / Slack / Browser endpoints + Session Token Least-Privilege 403
// ============================================================================

#[tokio::test]
async fn test_external_integrations_and_session_token_least_privilege() {
    // Use EMPTY CLANKERS_AUTH_TOKEN to prove AgentSession tokens are STILL
    // strictly enforced and blocked from non-integration endpoints!
    let (addr, state, server_handle, stub_handle) =
        spawn_test_server_with_external_stub("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Status endpoint
    let status: Value = client
        .get(format!("{base}/api/integrations/external/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status["linear"]["configured"], true);
    assert_eq!(status["slack"]["configured"], true);
    assert!(status.get("mock_integrations").is_none());

    // Mint scoped agent session token
    let session_tok = state.session_tokens.mint("chat-sec", "mock", "/tmp");

    // Allowed: Linear list & get
    let issues_resp = client
        .get(format!("{base}/api/integrations/linear/issues?q=ENG-101"))
        .bearer_auth(&session_tok.token)
        .send()
        .await
        .unwrap();
    assert_eq!(issues_resp.status(), 200);
    let issues_val: Value = issues_resp.json().await.unwrap();
    assert!(issues_val.get("mock").is_none());
    assert_eq!(issues_val["issues"][0]["identifier"], "ENG-101");

    // Allowed: Slack channels & history
    let ch_resp = client
        .get(format!("{base}/api/integrations/slack/channels"))
        .bearer_auth(&session_tok.token)
        .send()
        .await
        .unwrap();
    assert_eq!(ch_resp.status(), 200);

    // Allowed: Browser capture (automatically inherits chat_id from AgentSession!)
    let cap_resp = client
        .post(format!("{base}/api/integrations/browser/capture"))
        .bearer_auth(&session_tok.token)
        .json(&json!({ "url": "https://example.org", "title": "Example Org" }))
        .send()
        .await
        .unwrap();
    assert_eq!(cap_resp.status(), 201);
    let shot: Value = cap_resp.json().await.unwrap();
    assert_eq!(shot["chat_id"], "chat-sec");
    let shot_filename = shot["filename"].as_str().unwrap().to_string();

    // Allowed: GET /api/attachments/{filename}
    let att_get = client
        .get(format!("{base}/api/attachments/{shot_filename}"))
        .bearer_auth(&session_tok.token)
        .send()
        .await
        .unwrap();
    assert_eq!(att_get.status(), 200);

    // Allowed (200) for AgentSession under the expanded agent API allowlist:
    for path in [
        "/api/chats",
        "/api/agents",
        "/api/projects",
        "/api/team/state",
        "/api/ui/state",
    ] {
        let resp = client
            .get(format!("{base}{path}"))
            .bearer_auth(&session_tok.token)
            .send()
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            200,
            "AgentSession must be allowed on GET {path}"
        );
    }

    // Forbidden (403) for AgentSession:
    for (method, path) in [
        ("GET", "/api/settings"),
        ("PATCH", "/api/settings"),
        ("POST", "/api/ui/state"),
        ("POST", "/api/ui/command"),
        ("GET", "/api/approvals"),
        ("POST", "/api/approvals/appr-1/respond"),
        ("GET", "/api/permissions"),
        ("POST", "/api/permissions/perm-1/respond"),
        ("POST", "/api/agents"),
        ("POST", "/api/projects"),
        ("DELETE", "/api/chats/some-chat"),
        ("PATCH", "/api/chats/some-chat/extra"),
        ("POST", "/api/chats/some-chat/messages/stream"),
        ("GET", "/api/chats/some-chat/markdown-files"),
        ("GET", "/api/chats/some-chat/markdown-files/read"),
        ("GET", "/api/chats/some-chat/files/read"),
        ("GET", "/api/chats/some-chat/files/raw"),
        ("GET", "/api/chats/some-chat/doc-comments"),
        ("POST", "/api/chats/some-chat/doc-comments"),
        ("POST", "/api/chats/some-chat/doc-comments/mark-sent"),
        ("PATCH", "/api/doc-comments/dcmt-1"),
        ("DELETE", "/api/doc-comments/dcmt-1"),
        ("POST", "/api/team/personas"),
        ("POST", "/api/team/messages"),
        ("POST", "/api/team/reset"),
        ("POST", "/api/attachments"),
        ("DELETE", &format!("/api/attachments/{shot_filename}")),
    ] {
        let req = match method {
            "GET" => client.get(format!("{base}{path}")),
            "POST" => client.post(format!("{base}{path}")).json(&json!({})),
            "PATCH" => client.patch(format!("{base}{path}")).json(&json!({})),
            "DELETE" => client.delete(format!("{base}{path}")),
            _ => unreachable!(),
        };
        let resp = req.bearer_auth(&session_tok.token).send().await.unwrap();
        assert_eq!(
            resp.status(),
            403,
            "AgentSession must get 403 on {method} {path}"
        );
        let body: Value = resp.json().await.unwrap();
        assert_eq!(
            body["error"],
            format!("Forbidden: agent session tokens cannot access {method} {path}")
        );
    }

    server_handle.abort();
    stub_handle.abort();
}

// ============================================================================
// 4. Approval Gate Pause/Resume with Real `clankers` CLI Binary
//    (Approve with Edited Payload + Reject)
// ============================================================================

#[tokio::test]
async fn test_real_clankers_cli_approval_gate_edit_approve_and_reject() {
    let (addr, state, server_handle, stub_handle) =
        spawn_test_server_with_external_stub("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");
    let cli = clankers_cli_bin();
    let session_tok = state.session_tokens.mint("chat-cli-appr", "mock", "/tmp");

    // 4a. Spawn `clankers slack post` -> pauses at approval gate -> UI approves with edited text
    let child1 = Command::new(&cli)
        .args([
            "slack",
            "post",
            "C01-ENG",
            "--text",
            "Draft from agent",
            "--json",
        ])
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_SESSION_TOKEN", &session_tok.token)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    // Poll UI endpoint GET /api/approvals until pending approval appears
    let appr_id = loop {
        let pending: Vec<Value> = client
            .get(format!("{base}/api/approvals"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(first) = pending.first() {
            assert_eq!(first["source"], "slack");
            assert_eq!(first["action"], "slack.post");
            assert_eq!(first["chat_id"], "chat-cli-appr");
            assert_eq!(first["payload"]["text"], "Draft from agent");
            break first["id"].as_str().unwrap().to_string();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    // Approve with edited payload
    let approve_resp = client
        .post(format!("{base}/api/approvals/{appr_id}/respond"))
        .json(&json!({
            "decision": "approve",
            "edited_payload": {
                "channel": "C01-ENG",
                "text": "Approved and edited by human!"
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve_resp.status(), 200);

    let out1 = child1.wait_with_output().await.unwrap();
    assert!(
        out1.status.success(),
        "clankers CLI should succeed after approval; stderr={}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let cli_json: Value = serde_json::from_slice(&out1.stdout).unwrap();
    assert_eq!(cli_json["approved"], true);
    assert_eq!(cli_json["edited"], true);
    assert_eq!(cli_json["message"]["text"], "Approved and edited by human!");

    // Confirm Slack history contains the edited message
    let hist: Value = client
        .get(format!("{base}/api/integrations/slack/channels/C01-ENG/history"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(hist["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["text"] == "Approved and edited by human!"));

    // 4b. Spawn `clankers linear comment` -> UI rejects -> CLI exits non-zero
    let child2 = Command::new(&cli)
        .args([
            "linear",
            "comment",
            "ENG-101",
            "--body",
            "Premature comment",
            "--json",
        ])
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_SESSION_TOKEN", &session_tok.token)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    let appr_id2 = loop {
        let pending: Vec<Value> = client
            .get(format!("{base}/api/approvals"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if let Some(first) = pending.first() {
            assert_eq!(first["action"], "linear.comment");
            break first["id"].as_str().unwrap().to_string();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };

    let reject_resp = client
        .post(format!("{base}/api/approvals/{appr_id2}/respond"))
        .json(&json!({
            "decision": "reject",
            "reason": "Wait for CI green"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(reject_resp.status(), 200);

    let out2 = child2.wait_with_output().await.unwrap();
    assert!(!out2.status.success(), "rejected CLI call must exit non-zero");
    let stderr2 = String::from_utf8_lossy(&out2.stderr);
    assert!(
        stderr2.contains("403") || stderr2.to_lowercase().contains("reject"),
        "stderr should report rejection, got: {stderr2}"
    );

    // Ensure comment was NOT added to ENG-101
    let issue: Value = client
        .get(format!("{base}/api/integrations/linear/issues/ENG-101"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(!issue["issue"]["comments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["body"] == "Premature comment"));

    server_handle.abort();
    stub_handle.abort();
}

// ============================================================================
// 5. Context Pre-Fetch & Injection + Persisted Thoughts/ToolCalls/ContextItems
// ============================================================================

#[tokio::test]
async fn test_stream_chat_with_context_prefetch_and_persistence() {
    std::env::set_var("MOCK_ACP_FAST", "1");
    let (addr, state, server_handle) = spawn_test_server("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Set execution_mode="Off" so any permission check triggered by attached ENG-101 text
    // ("permission prompts") exercises the auto-approve path cleanly without blocking.
    let mut settings = state.db.get_settings().unwrap();
    settings.execution_mode = "Off".into();
    state.db.save_settings(&settings).unwrap();

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("New Chat".into()),
            model: Some("mock-default".into()),
            agent_id: Some("mock".into()),
            project_id: None,
            handoff_from_chat_id: None,
            ..Default::default()
        })
        .unwrap();

    let ctx_item = AttachedContextItem {
        id: "ctx-eng-101".into(),
        kind: "linear".into(),
        ref_id: "ENG-101".into(),
        title: "ENG-101: ACP persistence".into(),
        subtitle: "In Progress".into(),
        url: Some("https://linear.app/clankers/issue/ENG-101".into()),
        snippet: "Keep ACP stdio sessions warm".into(),
        metadata: None,
    };

    let resp = client
        .post(format!("{base}/api/chats/{}/messages/stream", chat.id))
        .json(&json!({
            "content": "Summarize the attached issue",
            "agent_id": "mock",
            "context_items": [ctx_item]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let sse_text = resp.text().await.unwrap();

    assert!(sse_text.contains("event: user_message"));
    assert!(sse_text.contains("event: thought"));
    assert!(sse_text.contains("event: tool_call"));
    assert!(sse_text.contains("event: plan"));
    assert!(sse_text.contains("event: delta"));
    assert!(sse_text.contains("event: done"));
    assert!(
        sse_text.contains("Attached context block detected and included"),
        "expected mock ACP to receive <attached_context>, got SSE:\n{sse_text}"
    );

    let msgs = state.db.list_messages(&chat.id).unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[0].context_items.len(), 1);
    assert_eq!(msgs[0].context_items[0].ref_id, "ENG-101");

    assert_eq!(msgs[1].role, "assistant");
    assert!(!msgs[1].thoughts.is_empty());
    assert!(!msgs[1].tool_calls.is_empty());
    assert_eq!(msgs[1].plan.len(), 2);
    assert!(msgs[1].plan.iter().all(|e| e.status == "completed"));
    assert!(msgs[1]
        .content
        .contains("Attached context block detected and included"));

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    server_handle.abort();
}

// ============================================================================
// 6. Full End-to-End Loop:
//    POST /messages/stream -> clankers-mock-acp -> `clankers` CLI -> Approval Gate -> UI Approve -> SSE Done
// ============================================================================

#[tokio::test]
async fn test_full_mock_acp_to_clankers_cli_to_approval_gate_loop() {
    std::env::set_var("MOCK_ACP_FAST", "1");
    let _ = clankers_cli_bin(); // assert binary is built
    let (addr, state, server_handle, stub_handle) =
        spawn_test_server_with_external_stub("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Set execution_mode="Off" so any permission check triggered by attached ENG-101 text
    // ("permission prompts") exercises the auto-approve path cleanly without blocking.
    let mut settings = state.db.get_settings().unwrap();
    settings.execution_mode = "Off".into();
    state.db.save_settings(&settings).unwrap();

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Full CLI Approval Loop".into()),
            model: Some("mock-default".into()),
            agent_id: Some("mock".into()),
            project_id: None,
            handoff_from_chat_id: None,
            ..Default::default()
        })
        .unwrap();

    // Launch streaming chat turn where mock ACP invokes `clankers slack post ...`
    let base_for_stream = base.clone();
    let chat_id_for_stream = chat.id.clone();
    let client_for_stream = client.clone();
    let stream_handle = tokio::spawn(async move {
        let resp = client_for_stream
            .post(format!(
                "{base_for_stream}/api/chats/{chat_id_for_stream}/messages/stream"
            ))
            .json(&json!({
                "content": "cli: slack post C01-ENG --text \"Hello from mock ACP via CLI\" --json",
                "agent_id": "mock"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        resp.text().await.unwrap()
    });

    // Wait for the approval request triggered by `clankers-mock-acp` -> `clankers` CLI
    let appr_id = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let pending: Vec<Value> = client
                .get(format!("{base}/api/approvals"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(found) = pending
                .iter()
                .find(|a| a["chat_id"] == chat.id && a["action"] == "slack.post")
            {
                return found["id"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("Timed out waiting for approval request from mock ACP -> clankers CLI");

    // Approve with edited text from the UI
    let approve_resp = client
        .post(format!("{base}/api/approvals/{appr_id}/respond"))
        .json(&json!({
            "decision": "approve",
            "edited_payload": {
                "channel": "C01-ENG",
                "text": "Hello from mock ACP (human approved)"
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve_resp.status(), 200);

    let sse_text = tokio::time::timeout(Duration::from_secs(15), stream_handle)
        .await
        .expect("Timed out waiting for SSE turn to complete")
        .unwrap();
    assert!(sse_text.contains("event: done"));
    assert!(
        sse_text.contains("Hello from mock ACP (human approved)"),
        "expected approved CLI output in assistant response, got:\n{sse_text}"
    );

    // Verify Slack history persisted the approved message
    let hist: Value = client
        .get(format!("{base}/api/integrations/slack/channels/C01-ENG/history"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(hist["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["text"] == "Hello from mock ACP (human approved)"));

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    server_handle.abort();
    stub_handle.abort();
}

// ============================================================================
// 7. Regression test: Multi-turn reused ACP session does not resend prior
//    assistant reply (which would spuriously re-trigger permissions on turn 2)
// ============================================================================

#[tokio::test]
async fn test_multiturn_reused_acp_session_skips_prior_assistant_reply() {
    std::env::set_var("MOCK_ACP_FAST", "1");
    let _ = clankers_cli_bin();
    let (addr, state, server_handle) = spawn_test_server("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Ensure execution_mode is "Ask every time" so a spurious permission would block!
    let mut settings = state.db.get_settings().unwrap();
    settings.execution_mode = "Ask every time".into();
    state.db.save_settings(&settings).unwrap();

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Multi-turn regression".into()),
            model: Some("mock-default".into()),
            agent_id: Some("mock".into()),
            project_id: None,
            handoff_from_chat_id: None,
            ..Default::default()
        })
        .unwrap();

    // Turn 1: triggers permission prompt -> approve once -> assistant message saved with "Permission decision"
    let base1 = base.clone();
    let cid1 = chat.id.clone();
    let cli1 = client.clone();
    let t1_handle = tokio::spawn(async move {
        let resp = cli1
            .post(format!("{base1}/api/chats/{cid1}/messages/stream"))
            .json(&json!({
                "content": "Please run permission check",
                "agent_id": "mock"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        resp.text().await.unwrap()
    });

    let perm_id = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let pending: Vec<Value> = client
                .get(format!("{base}/api/permissions"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(p) = pending.iter().find(|p| p["chat_id"] == chat.id) {
                return p["id"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("Turn 1 should request permission");

    client
        .post(format!("{base}/api/permissions/{perm_id}/respond"))
        .json(&json!({ "outcome": "selected", "option_id": "allow_once" }))
        .send()
        .await
        .unwrap();

    let sse1 = tokio::time::timeout(Duration::from_secs(10), t1_handle)
        .await
        .unwrap()
        .unwrap();
    assert!(sse1.contains("Permission decision: `selected:allow_once`"));

    // Turn 2 on SAME reused session: CLI slack post (does NOT contain "permission")
    // Must NOT trigger a spurious ACP permission request, only the Slack approval gate!
    let base2 = base.clone();
    let cid2 = chat.id.clone();
    let cli2 = client.clone();
    let t2_handle = tokio::spawn(async move {
        let resp = cli2
            .post(format!("{base2}/api/chats/{cid2}/messages/stream"))
            .json(&json!({
                "content": "cli: slack post C01-ENG --text \"Turn 2 clean\" --json",
                "agent_id": "mock"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        resp.text().await.unwrap()
    });

    let appr_id = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let perms: Vec<Value> = client
                .get(format!("{base}/api/permissions"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            assert!(
                perms.is_empty(),
                "Turn 2 must NOT trigger spurious permission request, got: {perms:?}"
            );

            let pending: Vec<Value> = client
                .get(format!("{base}/api/approvals"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(a) = pending
                .iter()
                .find(|a| a["chat_id"] == chat.id && a["action"] == "slack.post")
            {
                return a["id"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Turn 2 should reach Slack approval gate without hanging on permission");

    client
        .post(format!("{base}/api/approvals/{appr_id}/respond"))
        .json(&json!({ "decision": "approve" }))
        .send()
        .await
        .unwrap();

    let sse2 = tokio::time::timeout(Duration::from_secs(10), t2_handle)
        .await
        .unwrap()
        .unwrap();
    assert!(sse2.contains("event: done"));
    assert!(sse2.contains("Turn 2 clean"));
    assert!(
        !sse2.contains("Permission decision"),
        "Turn 2 must not contain spurious permission decision: {sse2}"
    );

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    server_handle.abort();
}

#[tokio::test]
async fn test_raw_attachment_upload_and_auth() {
    let ui_token = "test-ui-secret-token";
    let (addr, state, server_handle) = spawn_test_server(ui_token).await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    let payload: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

    // Upload raw binary bytes with UI bearer token
    let upload_resp = client
        .post(format!(
            "{base}/api/attachments/raw?name=fast%20shot.png&mime=image%2Fpng"
        ))
        .bearer_auth(ui_token)
        .header("Content-Type", "application/octet-stream")
        .body(payload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(upload_resp.status(), 201);

    let att: Value = upload_resp.json().await.unwrap();
    assert_eq!(att["original_name"], "fast shot.png");
    assert_eq!(att["mime"], "image/png");
    assert_eq!(att["is_image"], true);
    assert_eq!(att["size"], payload.len() as u64);
    let filename = att["filename"].as_str().unwrap();
    assert!(filename.ends_with(".png"));

    // Fetch uploaded attachment and verify exact raw bytes
    let get_resp = client
        .get(format!("{base}/api/attachments/{filename}"))
        .bearer_auth(ui_token)
        .send()
        .await
        .unwrap();
    assert_eq!(get_resp.status(), 200);
    let downloaded = get_resp.bytes().await.unwrap();
    assert_eq!(downloaded.as_ref(), payload.as_slice());

    // AgentSession token must be rejected with 403 Forbidden
    let session_tok = state.session_tokens.mint("chat-att-raw", "mock", "/tmp");
    let forbidden_resp = client
        .post(format!(
            "{base}/api/attachments/raw?name=blocked.png&mime=image%2Fpng"
        ))
        .bearer_auth(&session_tok.token)
        .header("Content-Type", "application/octet-stream")
        .body(payload)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_resp.status(), 403);

    server_handle.abort();
}

#[tokio::test]
async fn test_project_git_branches_defaults_and_worktree_chat() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Create a temp git repo with two branches: main and dev
    let repo_dir =
        std::env::temp_dir().join(format!("clankers-e2e-wt-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&repo_dir).unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo_dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-b", "main"]);
    run(&["config", "user.email", "test@clankers.local"]);
    run(&["config", "user.name", "Clankers Test"]);
    std::fs::write(repo_dir.join("README.md"), "hello\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-m", "init"]);
    run(&["checkout", "-b", "dev"]);
    std::fs::write(repo_dir.join("dev.txt"), "dev file\n").unwrap();
    run(&["add", "."]);
    run(&["commit", "-m", "dev commit"]);
    run(&["checkout", "main"]);

    let proj = state
        .db
        .create_project(CreateProjectReq {
            name: "TestRepo".into(),
            description: String::new(),
            path: Some(repo_dir.to_string_lossy().to_string()),
            color: "#1884fc".into(),
        })
        .unwrap();

    // 1. GET /api/projects/{id}/git/branches lists both branches
    let branches_resp: Value = client
        .get(format!("{base}/api/projects/{}/git/branches", proj.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(branches_resp["is_git_repo"], true);
    assert_eq!(branches_resp["current_branch"], "main");
    let branch_names: Vec<&str> = branches_resp["branches"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["name"].as_str())
        .collect();
    assert!(branch_names.contains(&"main"));
    assert!(branch_names.contains(&"dev"));

    // 2. PATCH /api/projects/{id} persists per-repo default_branch & default_use_worktree
    let patched: Value = client
        .patch(format!("{base}/api/projects/{}", proj.id))
        .json(&json!({
            "default_branch": "dev",
            "default_use_worktree": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(patched["default_branch"], "dev");
    assert_eq!(patched["default_use_worktree"], true);

    let listed_projects: Vec<Value> = client
        .get(format!("{base}/api/projects"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let reloaded_proj = listed_projects
        .iter()
        .find(|p| p["id"] == proj.id)
        .unwrap();
    assert_eq!(reloaded_proj["default_branch"], "dev");
    assert_eq!(reloaded_proj["default_use_worktree"], true);

    // 3. POST /api/chats with use_worktree: true creates isolated worktree and diffs from it
    let wt_chat_resp = client
        .post(format!("{base}/api/chats"))
        .json(&json!({
            "title": "New Chat",
            "project_id": proj.id,
            "branch": "dev",
            "use_worktree": true,
            "worktree_hint": "Fix branch picker"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(wt_chat_resp.status(), 201);
    let wt_chat: Value = wt_chat_resp.json().await.unwrap();
    let wt_chat_id = wt_chat["id"].as_str().unwrap();
    let wt_branch = wt_chat["branch"].as_str().unwrap();
    let wt_path_str = wt_chat["worktree_path"].as_str().unwrap();
    assert!(wt_branch.starts_with("clankers/fix-branch-picker-"));
    let wt_path = PathBuf::from(wt_path_str);
    assert!(wt_path.is_dir());
    assert!(wt_path.join("dev.txt").is_file());

    // Edit a file in the worktree and verify chat diff sees it while main repo remains clean
    std::fs::write(wt_path.join("dev.txt"), "dev file modified in worktree\n").unwrap();
    let diff_resp: Value = client
        .get(format!("{base}/api/chats/{wt_chat_id}/diff"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(diff_resp["available"], true);
    assert_eq!(diff_resp["branch"], wt_branch);
    assert!(diff_resp["raw_diff"]
        .as_str()
        .unwrap()
        .contains("dev file modified in worktree"));
    assert!(!repo_dir.join("dev.txt").exists());

    // 4. POST /api/chats with use_worktree: false and branch: "dev" checks out dev in repo_dir
    let direct_chat_resp = client
        .post(format!("{base}/api/chats"))
        .json(&json!({
            "title": "Direct checkout chat",
            "project_id": proj.id,
            "branch": "dev",
            "use_worktree": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(direct_chat_resp.status(), 201);
    let direct_chat: Value = direct_chat_resp.json().await.unwrap();
    let direct_chat_id = direct_chat["id"].as_str().unwrap();
    assert_eq!(direct_chat["branch"], "dev");
    assert!(direct_chat["worktree_path"].is_null());
    assert!(repo_dir.join("dev.txt").is_file());

    // 5. PATCH /api/chats/{id} with branch: "main" checks out main in repo_dir
    let switched_resp = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": "main" }))
        .send()
        .await
        .unwrap();
    assert_eq!(switched_resp.status(), 200);
    let switched_chat: Value = switched_resp.json().await.unwrap();
    assert_eq!(switched_chat["branch"], "main");
    assert!(switched_chat["worktree_path"].is_null());
    assert!(!repo_dir.join("dev.txt").exists());

    // 6. PATCH /api/chats/{id} with use_worktree: true creates a new worktree for the active chat
    let moved_wt_resp = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "use_worktree": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(moved_wt_resp.status(), 200);
    let moved_wt_chat: Value = moved_wt_resp.json().await.unwrap();
    let moved_wt_branch = moved_wt_chat["branch"].as_str().unwrap();
    let moved_wt_path = PathBuf::from(moved_wt_chat["worktree_path"].as_str().unwrap());
    assert!(moved_wt_branch.starts_with("clankers/direct-checkout-chat-"));
    assert!(moved_wt_path.is_dir());
    assert!(moved_wt_path.join("README.md").is_file());

    // 7a. PATCH /api/chats/{id} with branch: "dev" (without leave_worktree) checks out INSIDE the worktree
    //     and preserves worktree_path without modifying the primary repo checkout.
    let in_wt_switch_resp = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": "dev" }))
        .send()
        .await
        .unwrap();
    assert_eq!(in_wt_switch_resp.status(), 200);
    let in_wt_switch: Value = in_wt_switch_resp.json().await.unwrap();
    assert_eq!(in_wt_switch["branch"], "dev");
    assert_eq!(
        in_wt_switch["worktree_path"].as_str(),
        Some(moved_wt_path.to_string_lossy().as_ref())
    );
    assert!(moved_wt_path.join("dev.txt").is_file());
    assert!(
        !repo_dir.join("dev.txt").exists(),
        "primary repo must remain untouched on main"
    );

    // 7b. Switching a worktree chat to a branch already checked out in the main repo returns 409 Conflict
    //     and preserves the chat's worktree_path.
    let conflict_resp = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": "main" }))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict_resp.status(), 409);
    let conflict_body: Value = conflict_resp.json().await.unwrap();
    assert!(
        conflict_body["error"]
            .as_str()
            .unwrap_or("")
            .contains("worktree"),
        "expected worktree conflict message, got: {conflict_body:?}"
    );

    // 7c. Switch worktree back to its generated branch (still preserving worktree_path),
    //     then explicitly pass leave_worktree: true to check out dev in the primary repo.
    let restore_wt_resp = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": moved_wt_branch }))
        .send()
        .await
        .unwrap();
    assert_eq!(restore_wt_resp.status(), 200);
    let restore_wt: Value = restore_wt_resp.json().await.unwrap();
    assert_eq!(
        restore_wt["worktree_path"].as_str(),
        Some(moved_wt_path.to_string_lossy().as_ref())
    );

    let back_to_checkout_resp = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": "dev", "leave_worktree": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(back_to_checkout_resp.status(), 200);
    let back_to_checkout: Value = back_to_checkout_resp.json().await.unwrap();
    assert_eq!(back_to_checkout["branch"], "dev");
    assert!(back_to_checkout["worktree_path"].is_null());
    assert!(repo_dir.join("dev.txt").is_file());

    // 8. Active stream guard blocks branch switching with HTTP 409 while streaming,
    //    while allowing unrelated metadata updates (like title rename).
    {
        let mut streams = state.active_streams.lock().await;
        streams.insert(
            direct_chat_id.to_string(),
            crate::routes::ActiveStreamEntry {
                stream_id: "test-stream-1".into(),
                cancel_tx: None,
                snapshot: ActiveStreamSnapshot {
                    chat_id: direct_chat_id.to_string(),
                    content: String::new(),
                    thoughts: vec![],
                    tool_calls: vec![],
                    plan: vec![],
                    context_usage: None,
                    started_at_ms: 0,
                },
            },
        );
    }

    let blocked_switch = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": "main" }))
        .send()
        .await
        .unwrap();
    assert_eq!(blocked_switch.status(), 409);
    let blocked_body: Value = blocked_switch.json().await.unwrap();
    assert_eq!(
        blocked_body["error"],
        "Cannot switch branch while a response is streaming"
    );

    // Unrelated updates like title rename still succeed while streaming
    let rename_while_streaming = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "title": "Renamed while streaming" }))
        .send()
        .await
        .unwrap();
    assert_eq!(rename_while_streaming.status(), 200);

    // Another non-worktree chat on the same repo is also blocked while direct_chat_id streams
    let sibling_chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Sibling chat".into()),
            project_id: Some(proj.id.clone()),
            branch: Some("dev".into()),
            ..Default::default()
        })
        .unwrap();
    let sibling_blocked = client
        .patch(format!("{base}/api/chats/{}", sibling_chat.id))
        .json(&json!({ "branch": "main" }))
        .send()
        .await
        .unwrap();
    assert_eq!(sibling_blocked.status(), 409);

    // Once stream ends, branch switch succeeds again
    state.active_streams.lock().await.remove(direct_chat_id);
    let unblocked_switch = client
        .patch(format!("{base}/api/chats/{direct_chat_id}"))
        .json(&json!({ "branch": "main" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unblocked_switch.status(), 200);
    assert!(!repo_dir.join("dev.txt").exists());

    let _ = std::fs::remove_dir_all(&repo_dir);
    let _ = std::fs::remove_dir_all(&moved_wt_path);
    let _ = std::fs::remove_dir_all(&state.db.worktrees_dir);
    server_handle.abort();
}

// ============================================================================
// 9. Per-subscription permission mode: ACP Turbo (bypass) auto-allows,
//    switching back to default resumes interactive permission prompts
// ============================================================================

#[tokio::test]
async fn test_acp_permission_mode_bypass_and_toggle_back_to_default() {
    std::env::set_var("MOCK_ACP_FAST", "1");
    let _ = clankers_cli_bin();
    let (addr, state, server_handle) = spawn_test_server("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Enable Turbo (bypass) for ACP agents via PATCH /api/settings
    let patch_resp = client
        .patch(format!("{base}/api/settings"))
        .json(&json!({
            "execution_mode": "Ask every time",
            "acp_permission_mode": "turbo"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), 200);
    let patched: Value = patch_resp.json().await.unwrap();
    assert_eq!(patched["acp_permission_mode"], "bypass");

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Permission mode toggle".into()),
            model: Some("mock-default".into()),
            agent_id: Some("mock".into()),
            project_id: None,
            handoff_from_chat_id: None,
            ..Default::default()
        })
        .unwrap();

    // Turn 1 in Turbo (bypass): should auto-approve without waiting on /api/permissions
    let sse1 = tokio::time::timeout(Duration::from_secs(10), async {
        let resp = client
            .post(format!("{base}/api/chats/{}/messages/stream", chat.id))
            .json(&json!({
                "content": "Please run permission check in turbo mode",
                "agent_id": "mock"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        resp.text().await.unwrap()
    })
    .await
    .expect("Turn 1 in bypass mode should auto-allow without prompting");
    assert!(sse1.contains("Permission decision: `selected:allow_once`"));

    // Switch back to Default via PATCH /api/settings on the same live chat
    let patch_back = client
        .patch(format!("{base}/api/settings"))
        .json(&json!({ "acp_permission_mode": "default" }))
        .send()
        .await
        .unwrap();
    assert_eq!(patch_back.status(), 200);

    // Turn 2 in Default: must prompt interactively again
    let base2 = base.clone();
    let cid2 = chat.id.clone();
    let cli2 = client.clone();
    let t2_handle = tokio::spawn(async move {
        let resp = cli2
            .post(format!("{base2}/api/chats/{cid2}/messages/stream"))
            .json(&json!({
                "content": "Please run permission check in default mode",
                "agent_id": "mock"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        resp.text().await.unwrap()
    });

    let perm_id = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let pending: Vec<Value> = client
                .get(format!("{base}/api/permissions"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(p) = pending.iter().find(|p| p["chat_id"] == chat.id) {
                return p["id"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("Turn 2 in default mode should trigger an interactive permission request");

    client
        .post(format!("{base}/api/permissions/{perm_id}/respond"))
        .json(&json!({ "outcome": "selected", "option_id": "allow_once" }))
        .send()
        .await
        .unwrap();

    let sse2 = tokio::time::timeout(Duration::from_secs(10), t2_handle)
        .await
        .unwrap()
        .unwrap();
    assert!(sse2.contains("Permission decision: `selected:allow_once`"));

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    server_handle.abort();
}

#[tokio::test]
async fn test_active_stream_survives_sse_disconnect_and_resumes_from_snapshot() {
    std::env::set_var("MOCK_ACP_FAST", "1");
    let _ = clankers_cli_bin();
    let (addr, state, server_handle) = spawn_test_server("").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Resume Test".into()),
            model: Some("mock-default".into()),
            agent_id: Some("mock".into()),
            project_id: None,
            ..Default::default()
        })
        .unwrap();

    // Start SSE stream (triggers interactive permission request in default mode)
    let sse_base = base.clone();
    let sse_cid = chat.id.clone();
    let sse_client = client.clone();
    let sse_handle = tokio::spawn(async move {
        let resp = sse_client
            .post(format!("{sse_base}/api/chats/{sse_cid}/messages/stream"))
            .json(&json!({
                "content": "Please run permission check so we can refresh mid-stream",
                "agent_id": "mock"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let _ = resp.text().await;
    });

    // Wait until the stream is actively running and paused on permission
    let perm_id = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let pending: Vec<Value> = client
                .get(format!("{base}/api/permissions"))
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if let Some(p) = pending.iter().find(|p| p["chat_id"] == chat.id) {
                return p["id"].as_str().unwrap().to_string();
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    })
    .await
    .expect("expected permission request while stream is active");

    // Simulate a browser refresh by aborting the SSE HTTP request mid-stream
    sse_handle.abort();
    tokio::time::sleep(Duration::from_millis(50)).await;

    // GET /api/streams must STILL show the running session with accumulated state
    let active: Vec<ActiveStreamSnapshot> = client
        .get(format!("{base}/api/streams"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let snap = active
        .iter()
        .find(|s| s.chat_id == chat.id)
        .expect("expected active stream snapshot to survive SSE disconnect");
    assert!(snap.started_at_ms > 0);
    assert!(
        !snap.thoughts.is_empty() || !snap.tool_calls.is_empty() || !snap.plan.is_empty(),
        "expected snapshot to include pre-refresh stream state"
    );

    // Simulate WS reconnect: linearized snapshot + subscribe under active_streams lock
    let (mut rx, ws_snap) = {
        let map = state.active_streams.lock().await;
        let rx = state.events.subscribe();
        let snap = map.get(&chat.id).map(|e| e.snapshot.clone()).unwrap();
        (rx, snap)
    };

    // Approve the pending permission from the refreshed client
    let approve_resp = client
        .post(format!("{base}/api/permissions/{perm_id}/respond"))
        .json(&json!({ "outcome": "selected", "option_id": "allow_once" }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve_resp.status(), 200);

    // Collect remaining WS deltas until ChatDone
    let mut combined_content = ws_snap.content.clone();
    let done_msg = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(ServerEvent::ChatDelta { chat_id, text }) if chat_id == chat.id => {
                    combined_content.push_str(&text);
                }
                Ok(ServerEvent::ChatDone { chat_id, message }) if chat_id == chat.id => {
                    break message;
                }
                Ok(ServerEvent::ChatError { chat_id, error }) if chat_id == chat.id => {
                    panic!("unexpected chat error after refresh: {error}");
                }
                Ok(_) => {}
                Err(e) => panic!("event hub error: {e}"),
            }
        }
    })
    .await
    .expect("expected ChatDone on reconnected WS")
    .expect("expected saved assistant message in ChatDone");

    assert!(
        done_msg
            .content
            .contains("Permission decision: `selected:allow_once`"),
        "unexpected final content: {}",
        done_msg.content
    );
    assert_eq!(
        combined_content.trim_end(),
        done_msg.content,
        "snapshot + live WS deltas should exactly match persisted assistant message without duplicates or gaps"
    );

    // Once completed, GET /api/streams must be empty and DB must contain the message
    let remaining: Vec<ActiveStreamSnapshot> = client
        .get(format!("{base}/api/streams"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        !remaining.iter().any(|s| s.chat_id == chat.id),
        "expected stream to be removed from /api/streams after completion"
    );

    let msgs: Vec<ChatMessage> = client
        .get(format!("{base}/api/chats/{}/messages", chat.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(msgs.iter().any(|m| m.id == done_msg.id));

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    server_handle.abort();
}

#[tokio::test]
async fn test_acp_skills_endpoint_returns_available_commands() {
    let _ = clankers_cli_bin();
    let (addr, _state, server_handle) = spawn_test_server("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    let resp = client
        .get(format!("{base}/api/skills?agent_id=mock"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    let skills = body["skills"].as_array().expect("skills array");
    let names: Vec<&str> = skills
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert_eq!(names, vec!["plan", "review", "clank"]);
    assert_eq!(skills[0]["source"], "acp");
    assert_eq!(skills[1]["argument_hint"], "[branch]");
    assert_eq!(skills[2]["source"], "builtin");

    // Non-ACP agents (e.g. Claude Code) still receive built-in `/clank`
    let claude_resp = client
        .get(format!("{base}/api/skills?agent_id=claude"))
        .send()
        .await
        .unwrap();
    assert_eq!(claude_resp.status(), 200);
    let claude_body: Value = claude_resp.json().await.unwrap();
    let claude_skills = claude_body["skills"].as_array().expect("skills array");
    assert!(claude_skills
        .iter()
        .any(|s| s["name"] == "clank" && s["source"] == "builtin"));

    server_handle.abort();
}

#[tokio::test]
async fn test_context_window_usage_streams_persists_and_resets() {
    let _ = clankers_cli_bin();
    let (addr, state, server_handle) = spawn_test_server("").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    let chat: crate::models::Chat = client
        .post(format!("{base}/api/chats"))
        .json(&json!({
            "title": "Context Window Test",
            "agent_id": "mock",
            "model": "mock-default"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(chat.context_usage.is_none());

    let sse_resp = client
        .post(format!("{base}/api/chats/{}/messages/stream", chat.id))
        .json(&json!({
            "content": "Summarize repository status",
            "agent_id": "mock",
            "model": "mock-default"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), 200);
    let sse_body = sse_resp.text().await.unwrap();
    assert!(
        sse_body.contains("event: usage"),
        "expected SSE usage event in stream body, got: {sse_body}"
    );

    // Persisted on the chat record
    let fetched: crate::models::Chat = client
        .get(format!("{base}/api/chats/{}", chat.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let usage = fetched
        .context_usage
        .expect("expected context_usage persisted on chat");
    assert!(usage.used > 0);
    assert_eq!(usage.size, 200_000);
    assert_eq!(usage.source, "acp");
    assert!(usage.input_tokens.unwrap_or(0) > 0);
    assert!(usage.output_tokens.unwrap_or(0) > 0);

    // Resetting chat context clears persisted context_usage
    let reset_resp = client
        .post(format!("{base}/api/chats/{}/context/reset", chat.id))
        .send()
        .await
        .unwrap();
    assert_eq!(reset_resp.status(), 200);

    let after_reset: crate::models::Chat = client
        .get(format!("{base}/api/chats/{}", chat.id))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        after_reset.context_usage.is_none(),
        "expected context_usage to be cleared after context reset"
    );

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    server_handle.abort();
}

// ============================================================================
// Multi-Provider Headless Swarm Engine & `clankers swarm` CLI E2E
// ============================================================================

fn init_temp_git_repo(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir)
        .status()
        .unwrap();
    std::process::Command::new("git")
        .args(["config", "user.email", "test@clankers.local"])
        .current_dir(dir)
        .status()
        .unwrap();
    std::process::Command::new("git")
        .args(["config", "user.name", "Clankers Test"])
        .current_dir(dir)
        .status()
        .unwrap();
    std::fs::write(dir.join("README.md"), "# clankers swarm test\n").unwrap();
    std::process::Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .status()
        .unwrap();
    std::process::Command::new("git")
        .args(["commit", "-q", "-m", "init"])
        .current_dir(dir)
        .status()
        .unwrap();
}

#[tokio::test]
async fn test_swarm_lifecycle_cli_worktrees_overview_graph_and_ws_events() {
    let (addr, state, server_handle) = spawn_test_server("swarm-secret").await;
    let base = format!("http://{addr}");
    let cli = clankers_cli_bin();

    let repo_dir =
        std::env::temp_dir().join(format!("clankers-swarm-repo-{}", uuid::Uuid::new_v4()));
    init_temp_git_repo(&repo_dir);

    let mut ws_rx = state.events.subscribe();

    // 1. Create swarm via `clankers swarm init`
    let init_out = Command::new(&cli)
        .args([
            "swarm",
            "init",
            "--title",
            "Audit backend domain boundaries",
            "--repo",
            &repo_dir.to_string_lossy(),
            "--stall-secs",
            "0",
            "--json",
        ])
        .env_remove("CLANKERS_SESSION_TOKEN")
        .env_remove("CLANKERS_CLANK_ID")
        .env_remove("CLANKERS_CLANK_MEMBER")
        .env_remove("CLANKERS_SWARM_ID")
        .env_remove("CLANKERS_SWARM_MEMBER")
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_AUTH_TOKEN", "swarm-secret")
        .output()
        .await
        .unwrap();
    assert!(
        init_out.status.success(),
        "swarm init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    let init_json: Value = serde_json::from_slice(&init_out.stdout).unwrap();
    let swarm_id = init_json["id"].as_str().unwrap().to_string();

    // 2. Create channel + add sharded 2-worker group in `share` git worktrees via CLI
    let ch_out = Command::new(&cli)
        .args([
            "swarm",
            "channel",
            "create",
            "backend",
            "--topic",
            "Backend domains",
            "--swarm",
            &swarm_id,
        ])
        .env_remove("CLANKERS_SESSION_TOKEN")
        .env_remove("CLANKERS_CLANK_ID")
        .env_remove("CLANKERS_CLANK_MEMBER")
        .env_remove("CLANKERS_SWARM_ID")
        .env_remove("CLANKERS_SWARM_MEMBER")
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_AUTH_TOKEN", "swarm-secret")
        .output()
        .await
        .unwrap();
    assert!(ch_out.status.success());

    let add_out = Command::new(&cli)
        .args([
            "swarm",
            "add",
            "auditor",
            "--swarm",
            &swarm_id,
            "--backend",
            "mock",
            "--model",
            "mock-fast",
            "--workspace",
            "share",
            "--channel",
            "backend",
            "--task",
            "auth domain",
            "--task",
            "billing domain",
            "--brief",
            "Audit domain boundaries and report [done].",
            "--json",
        ])
        .env_remove("CLANKERS_SESSION_TOKEN")
        .env_remove("CLANKERS_CLANK_ID")
        .env_remove("CLANKERS_CLANK_MEMBER")
        .env_remove("CLANKERS_SWARM_ID")
        .env_remove("CLANKERS_SWARM_MEMBER")
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_AUTH_TOKEN", "swarm-secret")
        .output()
        .await
        .unwrap();
    assert!(
        add_out.status.success(),
        "swarm add failed: {}",
        String::from_utf8_lossy(&add_out.stderr)
    );
    let add_json: Value = serde_json::from_slice(&add_out.stdout).unwrap();
    let members = add_json["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    let wt1 = members[0]["workspace_path"].as_str().unwrap().to_string();
    let wt2 = members[1]["workspace_path"].as_str().unwrap().to_string();
    assert!(std::path::Path::new(&wt1).exists());
    assert!(std::path::Path::new(&wt2).exists());

    // 3. Wait for mock workers to finish and post [done] using their minted scoped session token
    tokio::time::sleep(Duration::from_millis(350)).await;

    // 4. Verify Overview & Graph endpoints
    let client = reqwest::Client::new();
    let ov: Value = client
        .get(format!("{base}/api/swarms/{swarm_id}/overview"))
        .bearer_auth("swarm-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ov["tasks_done"], 2);
    assert_eq!(ov["tasks_total"], 2);
    assert_eq!(ov["threads"][0]["status"], "done");

    let graph: Value = client
        .get(format!("{base}/api/swarms/{swarm_id}/graph"))
        .bearer_auth("swarm-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let edges = graph["edges"].as_array().unwrap();
    assert!(edges.iter().any(|e| e["kind"] == "spawn" && e["to"] == "auditor-1"));
    assert!(edges
        .iter()
        .any(|e| e["kind"] == "mention" && e["from"] == "auditor-1" && e["to"] == "coordinator"));

    // 5. Verify EventHub broadcasted `ServerEvent::SwarmEvent`
    let mut saw_swarm_event = false;
    while let Ok(ev) = ws_rx.try_recv() {
        if matches!(ev, ServerEvent::SwarmEvent { swarm_id: ref sid, .. } if sid == &swarm_id) {
            saw_swarm_event = true;
            break;
        }
    }
    assert!(saw_swarm_event, "expected ServerEvent::SwarmEvent on EventHub");

    // 6. Group kill deletes both share worktrees
    let kill_out = Command::new(&cli)
        .args(["swarm", "kill", "auditor", "--swarm", &swarm_id, "--json"])
        .env_remove("CLANKERS_SESSION_TOKEN")
        .env_remove("CLANKERS_CLANK_ID")
        .env_remove("CLANKERS_CLANK_MEMBER")
        .env_remove("CLANKERS_SWARM_ID")
        .env_remove("CLANKERS_SWARM_MEMBER")
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_AUTH_TOKEN", "swarm-secret")
        .output()
        .await
        .unwrap();
    assert!(kill_out.status.success());
    assert!(!std::path::Path::new(&wt1).exists());
    assert!(!std::path::Path::new(&wt2).exists());

    // 7. Coordinator [done] marks swarm done
    let post_out = Command::new(&cli)
        .args([
            "swarm",
            "post",
            "--swarm",
            &swarm_id,
            "--as",
            "coordinator",
            "[done] All audits verified.",
        ])
        .env_remove("CLANKERS_SESSION_TOKEN")
        .env_remove("CLANKERS_CLANK_ID")
        .env_remove("CLANKERS_CLANK_MEMBER")
        .env_remove("CLANKERS_SWARM_ID")
        .env_remove("CLANKERS_SWARM_MEMBER")
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_AUTH_TOKEN", "swarm-secret")
        .output()
        .await
        .unwrap();
    assert!(post_out.status.success());

    let snap: Value = client
        .get(format!("{base}/api/swarms/{swarm_id}"))
        .bearer_auth("swarm-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(snap["meta"]["status"], "done");

    state.swarms.shutdown_all();
    let _ = std::fs::remove_dir_all(&repo_dir);
    server_handle.abort();
}

#[tokio::test]
async fn test_swarm_quota_exhaustion_and_in_place_model_switch() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let created: Value = client
        .post(format!("{base}/api/swarms"))
        .json(&json!({ "title": "Quota switch test", "stall_secs": 0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let swarm_id = created["id"].as_str().unwrap().to_string();

    // Add worker that hits simulated quota exhaustion
    let add_resp = client
        .post(format!("{base}/api/swarms/{swarm_id}/members"))
        .json(&json!({
            "name": "ui-lane",
            "brief": "Polish card layout",
            "backend": "mock",
            "model": "mock-quota"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(add_resp.status(), 201);

    tokio::time::sleep(Duration::from_millis(250)).await;
    let members: Value = client
        .get(format!("{base}/api/swarms/{swarm_id}/members"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(members["members"][0]["quota_exhausted"], true);
    assert_eq!(members["members"][0]["state"], "waiting");

    // Switch model in-place and confirm worker resumes and completes
    let sw = client
        .patch(format!("{base}/api/swarms/{swarm_id}/members/ui-lane/model"))
        .json(&json!({
            "backend": "mock",
            "model": "mock-ok",
            "reason": "quota exhausted"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sw.status(), 200);

    tokio::time::sleep(Duration::from_millis(250)).await;
    let members2: Value = client
        .get(format!("{base}/api/swarms/{swarm_id}/members"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(members2["members"][0]["quota_exhausted"], false);
    assert_eq!(members2["members"][0]["model"], "mock-ok");
    assert!(members2["members"][0]["last_post_seq"].is_number());

    state.swarms.shutdown_all();
    server_handle.abort();
}

#[tokio::test]
async fn test_acp_session_persists_and_resumes_across_manager_restart() {
    let (_addr, state, server_handle) = spawn_test_server("").await;
    std::env::set_var("MOCK_ACP_FAST", "1");

    let cwd = std::env::temp_dir();
    let cwd_str = cwd.to_string_lossy().to_string();
    let settings = AppSettings {
        execution_mode: "Off".into(),
        antigravity_working_dir: cwd_str.clone(),
        ..Default::default()
    };

    let chat_id = "chat-acp-persist-test".to_string();

    // Turn 1 on the initial AcpSessionManager
    let (tx1, mut rx1) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx1, cancel_rx1) = oneshot::channel::<()>();
    let req1 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![mock_user_message("m1", &chat_id, "FIRST_UNIQUE_TOKEN_111")],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    state
        .acp_manager
        .stream_turn(req1, tx1, cancel_rx1)
        .await
        .expect("turn 1 should succeed");
    let mut out1 = String::new();
    while let Some(ev) = rx1.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out1.push_str(&t);
        }
    }
    assert!(out1.contains("FIRST_UNIQUE_TOKEN_111"));

    let sid1 = state
        .acp_manager
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("turn 1 live session should exist");

    let persisted = state
        .db
        .get_acp_session(&chat_id, "mock", &cwd_str)
        .unwrap()
        .expect("session should be persisted to SQLite after turn 1");
    assert_eq!(persisted.session_id, sid1);
    assert!(persisted.sent_message_ids.contains(&"m1".to_string()));
    assert_eq!(persisted.last_context_size, Some(200_000));

    // Simulate a backend restart / refresh: brand-new AcpSessionManager sharing the same DB
    let restarted_mgr = crate::acp_manager::AcpSessionManager::new(
        state.db.clone(),
        state.agents.clone(),
        state.mcp.clone(),
        crate::acp_manager::SessionTokenStore::new(),
        crate::ws::EventHub::new(),
        state.port,
    );

    // Turn 2 on restarted manager should resume sid1 and send ONLY m2 (not re-send m1)
    let (tx2, mut rx2) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx2, cancel_rx2) = oneshot::channel::<()>();
    let req2 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![
            mock_user_message("m1", &chat_id, "FIRST_UNIQUE_TOKEN_111"),
            mock_user_message("m2", &chat_id, "promptcheck SECOND_UNIQUE_TOKEN_222"),
        ],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    restarted_mgr
        .stream_turn(req2, tx2, cancel_rx2)
        .await
        .expect("turn 2 on restarted manager should succeed");
    let mut out2 = String::new();
    while let Some(ev) = rx2.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out2.push_str(&t);
        }
    }
    let sid2 = restarted_mgr
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("restarted manager should have live resumed session");
    assert_eq!(
        sid1, sid2,
        "restarted manager should resume the persisted ACP sessionId"
    );
    assert!(
        out2.contains("SECOND_UNIQUE_TOKEN_222"),
        "turn 2 should include new message"
    );
    assert!(
        !out2.contains("FIRST_UNIQUE_TOKEN_111"),
        "resumed session should NOT re-send already-sent message m1 (keeps prompt cache), got: {out2}"
    );

    // Expired persisted session should gracefully fall back to session/new with full history
    let expired = crate::db::PersistedAcpSession {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        cwd: cwd_str.clone(),
        session_id: "expired-sess-999".into(),
        sent_message_ids: vec!["m1".into(), "m2".into()],
        model: "mock-default".into(),
        last_context_size: Some(200_000),
    };
    state.db.upsert_acp_session(&expired).unwrap();

    let restarted_mgr2 = crate::acp_manager::AcpSessionManager::new(
        state.db.clone(),
        state.agents.clone(),
        state.mcp.clone(),
        crate::acp_manager::SessionTokenStore::new(),
        crate::ws::EventHub::new(),
        state.port,
    );
    let (tx3, mut rx3) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx3, cancel_rx3) = oneshot::channel::<()>();
    let req3 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![
            mock_user_message("m1", &chat_id, "FIRST_UNIQUE_TOKEN_111"),
            mock_user_message("m3", &chat_id, "promptcheck THIRD_UNIQUE_TOKEN_333"),
        ],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    restarted_mgr2
        .stream_turn(req3, tx3, cancel_rx3)
        .await
        .expect("turn 3 should fall back to session/new");
    let mut out3 = String::new();
    while let Some(ev) = rx3.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out3.push_str(&t);
        }
    }
    let sid3 = restarted_mgr2
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("fallback session should be live");
    assert_ne!(
        sid3, "expired-sess-999",
        "expired session must fall back to a fresh session/new"
    );
    assert!(
        out3.contains("FIRST_UNIQUE_TOKEN_111") && out3.contains("THIRD_UNIQUE_TOKEN_333"),
        "fallback fresh session should receive full history"
    );

    // Evicting chat sessions must also clear persisted SQLite rows
    let evicted = restarted_mgr2.evict_chat_sessions(&chat_id).await;
    assert_eq!(evicted, 1);
    assert!(
        state
            .db
            .get_acp_session(&chat_id, "mock", &cwd_str)
            .unwrap()
            .is_none(),
        "evict_chat_sessions must remove persisted ACP session from SQLite"
    );

    let _ = state.acp_manager.evict_chat_sessions(&chat_id).await;
    let _ = restarted_mgr.evict_chat_sessions(&chat_id).await;
    server_handle.abort();
}

#[tokio::test]
async fn test_acp_stop_cancel_keeps_live_session_and_resumes_next_message() {
    let (_addr, state, server_handle) = spawn_test_server("").await;
    std::env::set_var("MOCK_ACP_FAST", "1");

    let cwd = std::env::temp_dir();
    let cwd_str = cwd.to_string_lossy().to_string();
    let settings = AppSettings {
        execution_mode: "Off".into(),
        antigravity_working_dir: cwd_str.clone(),
        ..Default::default()
    };

    let chat_id = "chat-acp-stop-keeps-session".to_string();

    // Turn 1: normal turn establishes session + context
    let (tx1, mut rx1) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx1, cancel_rx1) = oneshot::channel::<()>();
    let req1 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![mock_user_message("m1", &chat_id, "INITIAL_CONTEXT_TOKEN_AAA")],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    state
        .acp_manager
        .stream_turn(req1, tx1, cancel_rx1)
        .await
        .expect("turn 1 should succeed");
    while rx1.recv().await.is_some() {}

    let sid1 = state
        .acp_manager
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("turn 1 session should be live");

    // Turn 2: streaming turn cancelled mid-execution (Stop button)
    let (tx2, mut rx2) = mpsc::channel::<AcpStreamEvent>(64);
    let (cancel_tx2, cancel_rx2) = oneshot::channel::<()>();
    let mgr2 = state.acp_manager.clone();
    let req2 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![
            mock_user_message("m1", &chat_id, "INITIAL_CONTEXT_TOKEN_AAA"),
            mock_user_message("m2", &chat_id, "waitcancel STOPPED_TURN_TOKEN_BBB"),
        ],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    let turn2_handle = tokio::spawn(async move { mgr2.stream_turn(req2, tx2, cancel_rx2).await });

    // Wait for partial chunk, then trigger Stop (cancel_tx2)
    let mut saw_partial = false;
    while let Some(ev) = rx2.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            if t.contains("Partial output before cancel") {
                saw_partial = true;
                break;
            }
        }
    }
    assert!(saw_partial, "expected partial output before clicking Stop");
    let _ = cancel_tx2.send(());
    while rx2.recv().await.is_some() {}
    turn2_handle
        .await
        .unwrap()
        .expect("cancelled turn should exit cleanly");

    // Live session must STILL be alive with the exact same sessionId!
    let sid_after_stop = state
        .acp_manager
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("ACP session must stay live after Stop");
    assert_eq!(
        sid1, sid_after_stop,
        "Stop must keep the same ACP sessionId instead of resetting"
    );

    // Turn 3: next message resumes on the same session and sends only m3 (not m1/m2)
    let (tx3, mut rx3) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx3, cancel_rx3) = oneshot::channel::<()>();
    let req3 = AcpTurnRequest {
        chat_id: chat_id.clone(),
        agent_id: "mock".into(),
        model: Some("mock-default".into()),
        project: None,
        workspace_override: None,
        branch: None,
        history: vec![
            mock_user_message("m1", &chat_id, "INITIAL_CONTEXT_TOKEN_AAA"),
            mock_user_message("m2", &chat_id, "waitcancel STOPPED_TURN_TOKEN_BBB"),
            mock_user_message("m3", &chat_id, "promptcheck RESUMED_AFTER_STOP_CCC"),
        ],
        context_block: String::new(),
        settings: settings.clone(),
        attachments_dir: state.db.attachments_dir.clone(),
    };
    state
        .acp_manager
        .stream_turn(req3, tx3, cancel_rx3)
        .await
        .expect("turn 3 after stop should succeed");
    let mut out3 = String::new();
    while let Some(ev) = rx3.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out3.push_str(&t);
        }
    }
    let sid3 = state
        .acp_manager
        .get_live_session_id(&chat_id, "mock", &cwd_str)
        .await
        .expect("session should remain live after turn 3");
    assert_eq!(sid1, sid3, "turn 3 must reuse the exact same session");
    assert!(out3.contains("RESUMED_AFTER_STOP_CCC"));
    assert!(
        !out3.contains("INITIAL_CONTEXT_TOKEN_AAA"),
        "turn 3 must NOT re-send prior messages after Stop, got: {out3}"
    );
    assert!(
        !out3.contains("STOPPED_TURN_TOKEN_BBB"),
        "turn 3 must NOT re-send the stopped message, got: {out3}"
    );

    let _ = state.acp_manager.evict_chat_sessions(&chat_id).await;
    server_handle.abort();
}

#[tokio::test]
async fn test_acp_keeps_session_on_noop_patch_branch_switch_and_transient_error() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    std::env::set_var("MOCK_ACP_FAST", "1");

    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // Create a temp git repo with main and dev branches
    let repo_dir =
        std::env::temp_dir().join(format!("clankers-keep-ctx-repo-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&repo_dir).unwrap();
    let run_git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo_dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.email", "test@clankers.local"]);
    run_git(&["config", "user.name", "Clankers Test"]);
    std::fs::write(repo_dir.join("README.md"), "hello\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "initial"]);
    run_git(&["checkout", "-b", "dev"]);
    run_git(&["checkout", "main"]);

    let repo_str = repo_dir.to_string_lossy().to_string();
    let proj = state
        .db
        .create_project(CreateProjectReq {
            name: "KeepCtxRepo".into(),
            description: String::new(),
            path: Some(repo_str.clone()),
            color: String::new(),
        })
        .unwrap();

    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Context Persistence Chat".into()),
            model: Some("mock-default".into()),
            agent_id: Some("mock".into()),
            project_id: Some(proj.id.clone()),
            branch: Some("main".into()),
            worktree_path: None,
            use_worktree: false,
            worktree_hint: None,
            handoff_from_chat_id: None,
            parent_chat_id: None,
            quoted_text: None,
            created_by: None,
            ..Default::default()
        })
        .unwrap();

    let settings = AppSettings {
        execution_mode: "Off".into(),
        antigravity_working_dir: repo_str.clone(),
        ..Default::default()
    };

    // Turn 1 establishes session
    let (tx1, mut rx1) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx1, cancel_rx1) = oneshot::channel::<()>();
    state
        .acp_manager
        .stream_turn(
            AcpTurnRequest {
                chat_id: chat.id.clone(),
                agent_id: "mock".into(),
                model: Some("mock-default".into()),
                project: Some(proj.clone()),
                workspace_override: None,
                branch: Some("main".into()),
                history: vec![mock_user_message("m1", &chat.id, "CTX_ORIGIN_111")],
                context_block: String::new(),
                settings: settings.clone(),
                attachments_dir: state.db.attachments_dir.clone(),
            },
            tx1,
            cancel_rx1,
        )
        .await
        .expect("turn 1 should succeed");
    while rx1.recv().await.is_some() {}

    let sid1 = state
        .acp_manager
        .get_live_session_id(&chat.id, "mock", &repo_str)
        .await
        .expect("turn 1 session should be live");

    // 1. No-op PATCH with same project_id and agent_id must NOT evict session
    let noop_resp = client
        .patch(format!("{base}/api/chats/{}", chat.id))
        .json(&json!({
            "project_id": proj.id,
            "agent_id": "mock"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(noop_resp.status(), 200);
    assert_eq!(
        state
            .acp_manager
            .get_live_session_id(&chat.id, "mock", &repo_str)
            .await
            .as_deref(),
        Some(sid1.as_str()),
        "no-op PATCH must not evict live ACP session"
    );

    // 2. In-place branch switch (main -> dev) must NOT evict session
    let branch_resp = client
        .patch(format!("{base}/api/chats/{}", chat.id))
        .json(&json!({ "branch": "dev" }))
        .send()
        .await
        .unwrap();
    assert_eq!(branch_resp.status(), 200);
    assert_eq!(
        state
            .acp_manager
            .get_live_session_id(&chat.id, "mock", &repo_str)
            .await
            .as_deref(),
        Some(sid1.as_str()),
        "in-place branch checkout must keep ACP session"
    );

    // 3. Transient turn error must keep persisted session so next turn resumes sid1
    let (tx_err, mut rx_err) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx_err, cancel_rx_err) = oneshot::channel::<()>();
    let err_res = state
        .acp_manager
        .stream_turn(
            AcpTurnRequest {
                chat_id: chat.id.clone(),
                agent_id: "mock".into(),
                model: Some("mock-default".into()),
                project: Some(proj.clone()),
                workspace_override: None,
                branch: Some("dev".into()),
                history: vec![
                    mock_user_message("m1", &chat.id, "CTX_ORIGIN_111"),
                    mock_user_message("m2", &chat.id, "trigger_transient_error"),
                ],
                context_block: String::new(),
                settings: settings.clone(),
                attachments_dir: state.db.attachments_dir.clone(),
            },
            tx_err,
            cancel_rx_err,
        )
        .await;
    while rx_err.recv().await.is_some() {}
    assert!(err_res.is_err(), "simulated transient error should return Err");

    // Persisted session must STILL be in SQLite!
    let persisted_after_err = state
        .db
        .get_acp_session(&chat.id, "mock", &repo_str)
        .unwrap()
        .expect("persisted ACP session must survive transient turn error");
    assert_eq!(persisted_after_err.session_id, sid1);

    // Next turn recovers and resumes sid1 without re-sending m1
    let (tx3, mut rx3) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx3, cancel_rx3) = oneshot::channel::<()>();
    state
        .acp_manager
        .stream_turn(
            AcpTurnRequest {
                chat_id: chat.id.clone(),
                agent_id: "mock".into(),
                model: Some("mock-default".into()),
                project: Some(proj.clone()),
                workspace_override: None,
                branch: Some("dev".into()),
                history: vec![
                    mock_user_message("m1", &chat.id, "CTX_ORIGIN_111"),
                    mock_user_message("m3", &chat.id, "promptcheck RECOVERED_TURN_333"),
                ],
                context_block: String::new(),
                settings: settings.clone(),
                attachments_dir: state.db.attachments_dir.clone(),
            },
            tx3,
            cancel_rx3,
        )
        .await
        .expect("recovery turn after transient error should succeed");
    let mut out3 = String::new();
    while let Some(ev) = rx3.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out3.push_str(&t);
        }
    }
    let sid3 = state
        .acp_manager
        .get_live_session_id(&chat.id, "mock", &repo_str)
        .await
        .expect("recovered session should be live");
    assert_eq!(
        sid1, sid3,
        "recovery turn after transient error must resume the same ACP sessionId"
    );
    assert!(out3.contains("RECOVERED_TURN_333"));
    assert!(
        !out3.contains("CTX_ORIGIN_111"),
        "resumed session after transient error should not re-send m1, got: {out3}"
    );

    let _ = state.acp_manager.evict_chat_sessions(&chat.id).await;
    let _ = std::fs::remove_dir_all(&repo_dir);
    server_handle.abort();
}

// ============================================================================
// 13. Automation Scope Isolation, Chat Ownership, and Non-SSE Chat Send
// ============================================================================

#[tokio::test]
async fn test_automation_scope_strict_pid_isolation_and_chat_ownership() {
    let (addr, state, server_handle) = spawn_test_server("ui-secret").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    // 1. Automation scope token for persona `pm`
    let auto_tok = state
        .session_tokens
        .mint("team-automation:pm", "team-automation", "/tmp/ws/pm");

    // Allowed: GET /api/health and GET /api/team/state
    assert_eq!(
        client
            .get(format!("{base}/api/health"))
            .bearer_auth(&auto_tok.token)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        client
            .get(format!("{base}/api/team/state"))
            .bearer_auth(&auto_tok.token)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );

    // Own pid trigger/post must pass auth middleware (not 403; route itself may be 404 until team lane lands)
    for own_path in [
        "/api/team/personas/pm/trigger",
        "/api/team/personas/pm/post",
    ] {
        let resp = client
            .post(format!("{base}{own_path}"))
            .bearer_auth(&auto_tok.token)
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_ne!(
            resp.status(),
            403,
            "Automation token must pass auth for own persona path {own_path}"
        );
    }

    // Cross-persona and all other routes MUST be 403
    for (method, path) in [
        ("POST", "/api/team/personas/eng/trigger"),
        ("POST", "/api/team/personas/eng/post"),
        ("POST", "/api/team/personas/pm/run"),
        ("POST", "/api/team/personas/pm/stop"),
        ("GET", "/api/team/personas/pm/triggers"),
        ("GET", "/api/chats"),
        ("POST", "/api/chats"),
        ("GET", "/api/agents"),
        ("GET", "/api/settings"),
        ("GET", "/api/integrations/linear/issues"),
    ] {
        let req = match method {
            "GET" => client.get(format!("{base}{path}")),
            "POST" => client.post(format!("{base}{path}")).json(&json!({})),
            _ => unreachable!(),
        };
        let resp = req.bearer_auth(&auto_tok.token).send().await.unwrap();
        assert_eq!(
            resp.status(),
            403,
            "Automation token must get 403 on {method} {path}"
        );
    }

    // 2. Chat ownership enforcement + ChatUpdated broadcast on POST /api/chats
    let mut events_rx = state.events.subscribe();

    // UI creates a chat (created_by = None)
    let ui_chat_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "title": "Human Chat",
            "agent_id": "mock",
            "model": "mock-default",
            "created_by": "spoofed-by-ui"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ui_chat_resp.status(), 201);
    let ui_chat: Value = ui_chat_resp.json().await.unwrap();
    let ui_chat_id = ui_chat["id"].as_str().unwrap().to_string();
    assert!(
        ui_chat["created_by"].is_null(),
        "UI-created chat must ignore spoofed created_by"
    );

    // Agent A creates a chat (attempting to spoof created_by in JSON)
    let agent_a = state.session_tokens.mint("team:pm", "claude", "/tmp");
    let agent_b = state.session_tokens.mint("team:eng", "claude", "/tmp");

    let agent_chat_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth(&agent_a.token)
        .json(&json!({
            "title": "PM Bot Chat",
            "agent_id": "mock",
            "model": "mock-default",
            "created_by": "team:eng"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(agent_chat_resp.status(), 201);
    let agent_chat: Value = agent_chat_resp.json().await.unwrap();
    let agent_chat_id = agent_chat["id"].as_str().unwrap().to_string();
    assert_eq!(
        agent_chat["created_by"], "team:pm",
        "created_by must come from session token, never JSON body"
    );

    // Verify ServerEvent::ChatUpdated was published for the bot-created chat
    let mut saw_bot_chat_updated = false;
    while let Ok(ev) = events_rx.try_recv() {
        if let ServerEvent::ChatUpdated(c) = ev {
            if c.id == agent_chat_id && c.created_by.as_deref() == Some("team:pm") {
                saw_bot_chat_updated = true;
            }
        }
    }
    assert!(
        saw_bot_chat_updated,
        "POST /api/chats must broadcast ServerEvent::ChatUpdated"
    );

    // Agent B can READ both UI's chat and Agent A's chat
    for cid in [&ui_chat_id, &agent_chat_id] {
        assert_eq!(
            client
                .get(format!("{base}/api/chats/{cid}"))
                .bearer_auth(&agent_b.token)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
        assert_eq!(
            client
                .get(format!("{base}/api/chats/{cid}/messages"))
                .bearer_auth(&agent_b.token)
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }

    // Agent B CANNOT send messages to or stop UI's chat or Agent A's chat
    for cid in [&ui_chat_id, &agent_chat_id] {
        let send_resp = client
            .post(format!("{base}/api/chats/{cid}/messages"))
            .bearer_auth(&agent_b.token)
            .json(&json!({ "content": "hijack attempt" }))
            .send()
            .await
            .unwrap();
        assert_eq!(send_resp.status(), 403);
        let send_body: Value = send_resp.json().await.unwrap();
        assert_eq!(
            send_body["error"],
            "Agent sessions may only drive chats they created"
        );

        let stop_resp = client
            .post(format!("{base}/api/chats/{cid}/stop"))
            .bearer_auth(&agent_b.token)
            .send()
            .await
            .unwrap();
        assert_eq!(stop_resp.status(), 403);
        let stop_body: Value = stop_resp.json().await.unwrap();
        assert_eq!(
            stop_body["error"],
            "Agent sessions may only drive chats they created"
        );
    }

    // Agent A CAN stop its own chat
    let own_stop = client
        .post(format!("{base}/api/chats/{agent_chat_id}/stop"))
        .bearer_auth(&agent_a.token)
        .send()
        .await
        .unwrap();
    assert_eq!(own_stop.status(), 200);

    // 3. GET /api/agents must redact env values for AgentSession callers (not for UiClient)
    let mut custom_env = std::collections::HashMap::new();
    custom_env.insert("CUSTOM_API_KEY".to_string(), "sk-super-secret-value".to_string());
    state
        .agents
        .upsert(crate::models::UpsertAgentReq {
            id: "secret-agent".into(),
            name: "Secret Agent".into(),
            description: "Custom agent with secret env".into(),
            transport: "acp".into(),
            command: "echo".into(),
            args: vec![],
            env: custom_env,
            default_model: "test".into(),
            enabled: true,
        })
        .unwrap();

    let ui_agents: Vec<Value> = client
        .get(format!("{base}/api/agents"))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ui_secret_agent = ui_agents
        .iter()
        .find(|a| a["id"] == "secret-agent")
        .expect("secret-agent should appear for UI");
    assert_eq!(
        ui_secret_agent["env"]["CUSTOM_API_KEY"],
        "sk-super-secret-value"
    );

    let agent_agents: Vec<Value> = client
        .get(format!("{base}/api/agents"))
        .bearer_auth(&agent_a.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let redacted_agent = agent_agents
        .iter()
        .find(|a| a["id"] == "secret-agent")
        .expect("secret-agent should appear for AgentSession");
    assert_eq!(
        redacted_agent["env"]["CUSTOM_API_KEY"], "",
        "AgentSession must never see secret env values in GET /api/agents"
    );

    // 4. POST /api/chats for AgentSession:
    //    - rejects targeting a branch without use_worktree (never switches primary repo)
    //    - strips worktree_path, parent_chat_id, handoff_from_chat_id, quoted_text
    let branch_no_wt_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth(&agent_a.token)
        .json(&json!({
            "title": "Unsafe Branch Switch",
            "branch": "other-branch",
            "use_worktree": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(branch_no_wt_resp.status(), 400);
    let branch_err: Value = branch_no_wt_resp.json().await.unwrap();
    assert_eq!(
        branch_err["error"],
        "agents must use --worktree to target a branch"
    );

    let stripped_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth(&agent_a.token)
        .json(&json!({
            "title": "Sanitized Agent Chat",
            "worktree_path": "/tmp",
            "parent_chat_id": ui_chat_id,
            "handoff_from_chat_id": ui_chat_id,
            "quoted_text": "forged quote"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(stripped_resp.status(), 201);
    let stripped_chat: Value = stripped_resp.json().await.unwrap();
    assert!(stripped_chat["worktree_path"].is_null());
    assert!(stripped_chat["parent_chat_id"].is_null());
    assert!(stripped_chat["handoff_from_chat_id"].is_null());
    assert!(stripped_chat["quoted_text"].is_null());

    server_handle.abort();
}

#[tokio::test]
async fn test_non_sse_chat_send_202_409_ws_broadcast_and_cli_roundtrip() {
    std::env::set_var("MOCK_ACP_FAST", "1");
    let cli = clankers_cli_bin();
    let (addr, state, server_handle) = spawn_test_server("ui-secret").await;
    let client = reqwest::Client::new();
    let base = format!("http://{addr}");

    let mut settings = state.db.get_settings().unwrap();
    settings.execution_mode = "Off".into();
    state.db.save_settings(&settings).unwrap();

    let agent_tok = state.session_tokens.mint("team:pm", "mock", "/tmp");

    // Create a chat owned by the agent token
    let created: Value = client
        .post(format!("{base}/api/chats"))
        .bearer_auth(&agent_tok.token)
        .json(&json!({
            "title": "Non-SSE Turn",
            "agent_id": "mock",
            "model": "mock-default"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let chat_id = created["id"].as_str().unwrap().to_string();

    // Verify 409 Conflict when chat is already in active_streams
    {
        let (tx, _rx) = oneshot::channel::<()>();
        state.active_streams.lock().await.insert(
            chat_id.clone(),
            crate::routes::ActiveStreamEntry {
                stream_id: "synthetic-stream".into(),
                cancel_tx: Some(tx),
                snapshot: ActiveStreamSnapshot {
                    chat_id: chat_id.clone(),
                    content: String::new(),
                    thoughts: vec![],
                    tool_calls: vec![],
                    plan: vec![],
                    context_usage: None,
                    started_at_ms: 0,
                },
            },
        );
    }
    let conflict_resp = client
        .post(format!("{base}/api/chats/{chat_id}/messages"))
        .bearer_auth(&agent_tok.token)
        .json(&json!({ "content": "should conflict" }))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict_resp.status(), 409);
    let conflict_body: Value = conflict_resp.json().await.unwrap();
    assert_eq!(conflict_body["error"], "Chat is already streaming");

    // Clear synthetic stream and test real 202 + WS broadcast
    state.active_streams.lock().await.remove(&chat_id);
    let mut events_rx = state.events.subscribe();

    let send_resp = client
        .post(format!("{base}/api/chats/{chat_id}/messages"))
        .bearer_auth(&agent_tok.token)
        .json(&json!({ "content": "Hello via non-SSE endpoint" }))
        .send()
        .await
        .unwrap();
    assert_eq!(send_resp.status(), 202);
    let send_body: Value = send_resp.json().await.unwrap();
    assert_eq!(send_body["stream_started"], true);
    assert_eq!(send_body["chat"]["id"], chat_id);
    assert_eq!(send_body["user_message"]["content"], "Hello via non-SSE endpoint");

    // Collect WS events until ChatDone arrives
    let mut saw_user_msg = false;
    let mut saw_snapshot = false;
    let mut saw_delta = false;
    let mut saw_done = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    while tokio::time::Instant::now() < deadline && !saw_done {
        match tokio::time::timeout(Duration::from_millis(500), events_rx.recv()).await {
            Ok(Ok(ServerEvent::ChatUserMessage(m))) if m.chat_id == chat_id => {
                saw_user_msg = true;
            }
            Ok(Ok(ServerEvent::ChatStreamSnapshot(s))) if s.chat_id == chat_id => {
                saw_snapshot = true;
            }
            Ok(Ok(ServerEvent::ChatDelta { chat_id: cid, .. })) if cid == chat_id => {
                saw_delta = true;
            }
            Ok(Ok(ServerEvent::ChatDone {
                chat_id: cid,
                message,
            })) if cid == chat_id => {
                assert!(message.is_some(), "expected saved assistant message on ChatDone");
                saw_done = true;
            }
            _ => {}
        }
    }
    assert!(saw_user_msg, "expected ChatUserMessage WS event");
    assert!(saw_snapshot, "expected ChatStreamSnapshot WS event");
    assert!(saw_delta, "expected ChatDelta WS event");
    assert!(saw_done, "expected ChatDone WS event");

    let msgs = state.db.list_messages(&chat_id).unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[1].role, "assistant");
    assert!(!msgs[1].content.trim().is_empty());

    // CLI roundtrip: `clankers chats create --prompt ... --wait --json`
    let cli_create_out = Command::new(&cli)
        .args([
            "chats",
            "create",
            "--title",
            "CLI Wait Chat",
            "--agent",
            "mock",
            "--model",
            "mock-default",
            "--prompt",
            "Reply to CLI wait test",
            "--wait",
            "--timeout",
            "30",
            "--json",
        ])
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_SESSION_TOKEN", &agent_tok.token)
        .output()
        .await
        .unwrap();
    assert!(
        cli_create_out.status.success(),
        "clankers chats create --wait failed: stderr={}",
        String::from_utf8_lossy(&cli_create_out.stderr)
    );
    let assistant_msg: Value = serde_json::from_slice(&cli_create_out.stdout).unwrap();
    assert_eq!(assistant_msg["role"], "assistant");
    let cli_chat_id = assistant_msg["chat_id"].as_str().unwrap().to_string();
    assert!(!assistant_msg["content"].as_str().unwrap().trim().is_empty());

    // CLI read commands with agent session token
    for args in [
        vec!["chats", "list", "--json"],
        vec!["chats", "get", &cli_chat_id, "--json"],
        vec!["chats", "messages", &cli_chat_id, "--limit", "5", "--json"],
        vec!["agents", "list", "--json"],
        vec!["projects", "list", "--json"],
        vec!["skills", "list", "--json"],
        vec!["team", "status", "--json"],
        vec!["team", "personas", "--json"],
    ] {
        let out = Command::new(&cli)
            .args(&args)
            .env("CLANKERS_API_URL", &base)
            .env("CLANKERS_SESSION_TOKEN", &agent_tok.token)
            .output()
            .await
            .unwrap();
        assert!(
            out.status.success(),
            "clankers {:?} failed: stderr={}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let parsed: Result<Value, _> = serde_json::from_slice(&out.stdout);
        assert!(parsed.is_ok(), "clankers {:?} should return valid JSON", args);
    }

    // CLI `--wait` on an errored turn (on `chat_id`, which already has a prior assistant reply)
    // must NOT return the previous turn's stale reply; it must exit 1 with a no-reply error.
    let errored_turn_out = Command::new(&cli)
        .args([
            "chats",
            "send",
            &chat_id,
            "--text",
            "trigger_transient_error",
            "--wait",
            "--timeout",
            "15",
            "--json",
        ])
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_SESSION_TOKEN", &agent_tok.token)
        .output()
        .await
        .unwrap();
    assert_eq!(
        errored_turn_out.status.code(),
        Some(1),
        "expected exit code 1 when turn produces no reply, got {:?}, stdout={}, stderr={}",
        errored_turn_out.status.code(),
        String::from_utf8_lossy(&errored_turn_out.stdout),
        String::from_utf8_lossy(&errored_turn_out.stderr),
    );
    assert!(
        String::from_utf8_lossy(&errored_turn_out.stderr)
            .contains("turn produced no reply (see chat for error)"),
        "expected no-reply error message, got: {}",
        String::from_utf8_lossy(&errored_turn_out.stderr)
    );

    // CLI `--wait --timeout 1` exits with code 2 when stream does not finish in time
    let mut ask_settings = state.db.get_settings().unwrap();
    ask_settings.execution_mode = "Ask every time".into();
    state.db.save_settings(&ask_settings).unwrap();

    let timeout_out = Command::new(&cli)
        .args([
            "chats",
            "send",
            &cli_chat_id,
            "--text",
            "Please run envcheck with permission",
            "--wait",
            "--timeout",
            "1",
        ])
        .env("CLANKERS_API_URL", &base)
        .env("CLANKERS_SESSION_TOKEN", &agent_tok.token)
        .output()
        .await
        .unwrap();
    assert_eq!(
        timeout_out.status.code(),
        Some(2),
        "expected exit code 2 on --wait timeout, got {:?}, stderr={}",
        timeout_out.status.code(),
        String::from_utf8_lossy(&timeout_out.stderr)
    );

    // Clean up active stream and sessions
    let _ = client
        .post(format!("{base}/api/chats/{cli_chat_id}/stop"))
        .bearer_auth(&agent_tok.token)
        .send()
        .await;
    let _ = state.acp_manager.evict_chat_sessions(&chat_id).await;
    let _ = state.acp_manager.evict_chat_sessions(&cli_chat_id).await;
    server_handle.abort();
}

// ============================================================================
// Markdown Files Discovery, Safe Reading, and Inline Doc Comments HTTP E2E
// ============================================================================

#[tokio::test]
async fn test_markdown_files_and_doc_comments_http_e2e() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // Prepare a temp git repo workspace + an external directory
    let workspace = std::env::temp_dir().join(format!(
        "clankers-e2e-md-ws-{}",
        uuid::Uuid::new_v4()
    ));
    let outside = std::env::temp_dir().join(format!(
        "clankers-e2e-md-out-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(workspace.join("docs")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();

    let run_git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(&workspace)
            .status()
            .expect("git must be installed");
        assert!(status.success(), "git {:?} failed", args);
    };
    run_git(&["init"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test User"]);

    std::fs::write(workspace.join("README.md"), "# Initial README\n").unwrap();
    std::fs::write(workspace.join("docs/guide.md"), "# Guide\nStep 1\n").unwrap();
    run_git(&["add", "."]);
    run_git(&["commit", "-m", "init"]);

    // Modify README.md and create untracked docs/spec-audit.md + literal percent filename + .env + huge file > 2MB
    std::fs::write(workspace.join("README.md"), "# Updated README\nLine 2\n").unwrap();
    std::fs::write(
        workspace.join("docs/spec-audit.md"),
        "# Spec Audit\n\n## Findings\n- Finding 1\n",
    )
    .unwrap();
    std::fs::write(workspace.join("docs/a%20b.md"), "# Literal Percent\n").unwrap();
    std::fs::write(workspace.join(".env"), "API_SECRET=do-not-leak\n").unwrap();
    std::fs::write(
        workspace.join("docs/oversized.md"),
        vec![b'x'; (crate::markdown_files::MAX_READ_BYTES as usize) + 128],
    )
    .unwrap();

    let ext_allowed = outside.join("plan.md");
    std::fs::write(&ext_allowed, "# External Plan\nDetails\n").unwrap();
    let ext_secret = outside.join("unreferenced.md");
    std::fs::write(&ext_secret, "# Secret\n").unwrap();
    let ext_passwords = outside.join("passwords.txt");
    std::fs::write(&ext_passwords, "top-secret\n").unwrap();

    // Create project & chat pointing at this workspace
    let proj = state
        .db
        .create_project(CreateProjectReq {
            name: "Spec Repo".into(),
            description: String::new(),
            path: Some(workspace.to_string_lossy().to_string()),
            color: "#1884fc".into(),
        })
        .unwrap();
    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("Audit Chat".into()),
            project_id: Some(proj.id.clone()),
            ..Default::default()
        })
        .unwrap();

    // Persist an assistant message referencing docs/guide.md + external plan.md
    let msg = state
        .db
        .create_message_full(
            &chat.id,
            "assistant",
            &format!(
                "Reviewed `docs/guide.md` and external plan [Plan](file://{}).",
                ext_allowed.to_string_lossy()
            ),
            Some("neon"),
            vec![],
            vec![],
            vec![crate::models::ToolCallRecord {
                id: "tc-spec".into(),
                title: "write_file".into(),
                kind: "write".into(),
                status: "completed".into(),
                input: Some(json!({ "file_path": "docs/spec-audit.md" })),
                output: None,
                diff: None,
            }],
            vec![],
            vec![],
        )
        .unwrap();

    // 1. POST /api/chats/{id}/doc-comments (validation, security boundary, + creation)
    let bad_resp = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({ "file_path": "docs/spec-audit.md", "body": "   " }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), 400);

    // Invalid line range (line_end < line_start) -> 400
    let bad_range = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": "docs/spec-audit.md",
            "line_start": 10,
            "line_end": 5,
            "body": "Bad range"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_range.status(), 400);

    // Security: cannot use POST /doc-comments to allowlist an unreferenced outside file -> 403
    let evil_comment_txt = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": ext_passwords.to_string_lossy(),
            "body": "try to allowlist passwords.txt"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(evil_comment_txt.status(), 403);

    // Subsequent read of that outside file must STILL be 403
    let still_forbidden = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", ext_passwords.to_string_lossy().as_ref())])
        .send()
        .await
        .unwrap();
    assert_eq!(still_forbidden.status(), 403);

    // Security: cannot comment on non-markdown/text files inside workspace (.env) -> 403
    let evil_comment_env = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": ".env",
            "body": "secret"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(evil_comment_env.status(), 403);

    // Valid comment on explicitly referenced external file -> 201
    let ext_comment_resp = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": ext_allowed.to_string_lossy(),
            "body": "Refine external plan details"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ext_comment_resp.status(), 201);

    let create_resp = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": "./docs/spec-audit.md",
            "quote": "- Finding 1",
            "heading": "Findings",
            "block_index": 2,
            "line_start": 4,
            "line_end": 4,
            "body": "Add concrete repro steps."
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_resp.status(), 201);
    let created: Value = create_resp.json().await.unwrap();
    let comment_id = created["id"].as_str().unwrap().to_string();
    assert_eq!(created["file_path"], "docs/spec-audit.md");
    assert_eq!(created["status"], "open");
    assert_eq!(created["body"], "Add concrete repro steps.");

    // 2. GET /api/chats/{id}/markdown-files
    let list_resp = client
        .get(format!("{base}/api/chats/{}/markdown-files", chat.id))
        .send()
        .await
        .unwrap();
    assert_eq!(list_resp.status(), 200);
    let listed: Value = list_resp.json().await.unwrap();
    assert_eq!(listed["chat_id"], chat.id);
    let files = listed["files"].as_array().unwrap();

    let spec_entry = files
        .iter()
        .find(|f| f["path"] == "docs/spec-audit.md")
        .expect("docs/spec-audit.md should be discovered");
    assert_eq!(spec_entry["source"], "generated");
    assert_eq!(spec_entry["open_comment_count"], 1);
    assert_eq!(spec_entry["total_comment_count"], 1);
    assert_eq!(spec_entry["message_id"], msg.id);

    let readme_entry = files
        .iter()
        .find(|f| f["path"] == "README.md")
        .expect("README.md should be discovered from git diff");
    assert_eq!(readme_entry["source"], "modified");

    let guide_entry = files
        .iter()
        .find(|f| f["path"] == "docs/guide.md")
        .expect("docs/guide.md should be discovered from message content");
    assert_eq!(guide_entry["source"], "referenced");

    let ext_canon = std::fs::canonicalize(&ext_allowed)
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert!(
        files.iter().any(|f| f["path"] == ext_canon),
        "external referenced plan.md should be discovered"
    );

    // 3. GET /api/chats/{id}/markdown-files/read
    let read_ws = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", "docs/spec-audit.md#L1-L4")])
        .send()
        .await
        .unwrap();
    assert_eq!(read_ws.status(), 200);
    let ws_doc: Value = read_ws.json().await.unwrap();
    assert_eq!(ws_doc["path"], "docs/spec-audit.md");
    assert_eq!(ws_doc["is_markdown"], true);
    assert_eq!(ws_doc["outside_workspace"], false);
    assert_eq!(ws_doc["line_count"], 4);
    assert!(ws_doc["content"].as_str().unwrap().contains("Finding 1"));

    // Read explicitly referenced external file -> 200 OK
    let read_ext = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", ext_allowed.to_string_lossy().as_ref())])
        .send()
        .await
        .unwrap();
    assert_eq!(read_ext.status(), 200);
    let ext_doc: Value = read_ext.json().await.unwrap();
    assert_eq!(ext_doc["outside_workspace"], true);
    assert_eq!(ext_doc["name"], "plan.md");

    // Security: traversal -> 403
    let trav = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", "../../../etc/passwd")])
        .send()
        .await
        .unwrap();
    assert_eq!(trav.status(), 403);

    // Security: unreferenced external .md -> 403
    let unref = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", ext_secret.to_string_lossy().as_ref())])
        .send()
        .await
        .unwrap();
    assert_eq!(unref.status(), 403);

    // Security: non-markdown/text file inside workspace (.env) -> 403
    let env_read = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", ".env")])
        .send()
        .await
        .unwrap();
    assert_eq!(env_read.status(), 403);

    // Literal percent-encoded filename `a%20b.md` is not double-decoded -> 200
    let pct_read = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", "docs/a%20b.md")])
        .send()
        .await
        .unwrap();
    assert_eq!(pct_read.status(), 200);
    let pct_doc: Value = pct_read.json().await.unwrap();
    assert_eq!(pct_doc["name"], "a%20b.md");
    assert_eq!(pct_doc["content"], "# Literal Percent\n");

    // Size cap > 2MB -> 413
    let big = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", "docs/oversized.md")])
        .send()
        .await
        .unwrap();
    assert_eq!(big.status(), 413);

    // Missing file inside workspace -> 404
    let missing = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", "docs/nope.md")])
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);

    // 4. GET /api/chats/{id}/doc-comments (filtered + unfiltered)
    let list_c = client
        .get(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .query(&[("file_path", "docs/spec-audit.md")])
        .send()
        .await
        .unwrap();
    assert_eq!(list_c.status(), 200);
    let comments_json: Value = list_c.json().await.unwrap();
    assert_eq!(comments_json["comments"].as_array().unwrap().len(), 1);

    // 5. PATCH /api/doc-comments/{comment_id}
    let bad_patch = client
        .patch(format!("{base}/api/doc-comments/{comment_id}"))
        .json(&json!({ "status": "bogus" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_patch.status(), 400);

    let ok_patch = client
        .patch(format!("{base}/api/doc-comments/{comment_id}"))
        .json(&json!({
            "body": "Add concrete repro steps and severity.",
            "heading": null
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_patch.status(), 200);
    let patched: Value = ok_patch.json().await.unwrap();
    assert_eq!(patched["body"], "Add concrete repro steps and severity.");
    assert!(patched["heading"].is_null());

    // 6. POST /api/chats/{id}/doc-comments/mark-sent
    let mark_resp = client
        .post(format!("{base}/api/chats/{}/doc-comments/mark-sent", chat.id))
        .json(&json!({
            "comment_ids": [comment_id],
            "sent_message_id": msg.id
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(mark_resp.status(), 200);
    let marked: Value = mark_resp.json().await.unwrap();
    let marked_arr = marked["comments"].as_array().unwrap();
    assert_eq!(marked_arr.len(), 1);
    assert_eq!(marked_arr[0]["status"], "sent");
    assert_eq!(marked_arr[0]["sent_message_id"], msg.id);

    // 7. DELETE /api/doc-comments/{comment_id}
    let del_resp = client
        .delete(format!("{base}/api/doc-comments/{comment_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(del_resp.status(), 200);
    let del_json: Value = del_resp.json().await.unwrap();
    assert_eq!(del_json["deleted"], true);

    let del_again = client
        .delete(format!("{base}/api/doc-comments/{comment_id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(del_again.status(), 404);

    // 8. After clearing chat messages, previously commented external file remains readable via comment allowlist
    let clear_resp = client
        .delete(format!("{base}/api/chats/{}/messages", chat.id))
        .send()
        .await
        .unwrap();
    assert_eq!(clear_resp.status(), 200);

    let read_ext_after_clear = client
        .get(format!("{base}/api/chats/{}/markdown-files/read", chat.id))
        .query(&[("path", ext_allowed.to_string_lossy().as_ref())])
        .send()
        .await
        .unwrap();
    assert_eq!(read_ext_after_clear.status(), 200);

    let _ = std::fs::remove_dir_all(&workspace);
    let _ = std::fs::remove_dir_all(&outside);
    server_handle.abort();
}

#[tokio::test]
async fn test_universal_file_viewer_endpoints_e2e() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let workspace = std::env::temp_dir().join(format!("clankers-fv-ws-{}", uuid::Uuid::new_v4()));
    let outside = std::env::temp_dir().join(format!("clankers-fv-out-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(workspace.join("src")).unwrap();
    std::fs::create_dir_all(workspace.join("assets")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();

    // Populate representative file types inside workspace
    std::fs::write(workspace.join("README.md"), "# Hello\nWorld\n").unwrap();
    std::fs::write(workspace.join("src/main.rs"), "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
    std::fs::write(workspace.join("config.json"), "{\"ok\":true,\"items\":[1,2]}\n").unwrap();
    std::fs::write(workspace.join("metrics.csv"), "k,v\na,1\nb,2\n").unwrap();
    std::fs::write(
        workspace.join("assets/icon.svg"),
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"></svg>",
    )
    .unwrap();
    std::fs::write(workspace.join("preview.html"), "<h1>Hi</h1><script>alert(1)</script>").unwrap();
    std::fs::write(workspace.join("report.pdf"), b"%PDF-1.4\n%fake\n").unwrap();
    std::fs::write(workspace.join("assets/shot.png"), b"\x89PNG\r\n\x1a\n0123456789ABCDEF").unwrap();
    std::fs::write(workspace.join("assets/clip.mp4"), b"0123456789ABCDEFGHIJ").unwrap();
    std::fs::write(workspace.join("assets/sound.mp3"), b"ID3fakeaudiobytes").unwrap();
    std::fs::write(workspace.join("assets/font.woff2"), b"wOF2fakefont").unwrap();
    std::fs::write(workspace.join("assets/archive.bin"), b"\x00\x01\x02\x03binary\x00").unwrap();
    std::fs::write(workspace.join("CUSTOM_NOTES"), "Plain UTF-8 without extension\n").unwrap();
    // Sensitive files that must always be blocked
    std::fs::write(workspace.join(".env"), "API_KEY=secret\n").unwrap();
    std::fs::write(workspace.join("private.key"), "-----BEGIN PRIVATE KEY-----\n").unwrap();
    std::fs::write(workspace.join(".env.example"), "API_KEY=replace-me\n").unwrap();

    // External files (one referenced image, one unreferenced code file, one referenced .env)
    let ext_png = outside.join("ext-shot.png");
    std::fs::write(&ext_png, b"\x89PNG\r\n\x1a\nEXTERNAL").unwrap();
    let ext_secret_rs = outside.join("unreferenced.rs");
    std::fs::write(&ext_secret_rs, "fn secret() {}\n").unwrap();
    let ext_env = outside.join(".env");
    std::fs::write(&ext_env, "SECRET=nope\n").unwrap();

    let project = state
        .db
        .create_project(CreateProjectReq {
            name: "FileViewer Test".into(),
            description: String::new(),
            path: Some(workspace.to_string_lossy().to_string()),
            color: String::new(),
        })
        .unwrap();
    let chat = state
        .db
        .create_chat(CreateChatReq {
            title: Some("File Viewer".into()),
            project_id: Some(project.id),
            ..Default::default()
        })
        .unwrap();

    // Reference external PNG and external .env in a chat message
    state
        .db
        .create_message(
            &chat.id,
            "assistant",
            &format!(
                "Captured [shot](file://{}) and mentioned {}",
                ext_png.to_string_lossy(),
                ext_env.to_string_lossy()
            ),
            Some("neon"),
            vec![],
        )
        .unwrap();

    // 1. Check classification & text content for text-based kinds
    for (rel, expected_kind, expect_content) in [
        ("README.md", "markdown", true),
        ("src/main.rs:1-3", "code", true),
        ("config.json", "json", true),
        ("metrics.csv", "csv", true),
        ("assets/icon.svg", "svg", true),
        ("preview.html", "html", true),
        ("CUSTOM_NOTES", "text", true),
        (".env.example", "text", true),
        ("report.pdf", "pdf", false),
        ("assets/shot.png", "image", false),
        ("assets/clip.mp4", "video", false),
        ("assets/sound.mp3", "audio", false),
        ("assets/font.woff2", "font", false),
        ("assets/archive.bin", "binary", false),
    ] {
        let resp = client
            .get(format!("{base}/api/chats/{}/files/read", chat.id))
            .query(&[("path", rel)])
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "expected 200 for {rel}");
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["viewer_kind"], expected_kind, "wrong kind for {rel}");
        assert_eq!(body["content"].is_string(), expect_content, "content mismatch for {rel}");
        assert!(body["raw_url"].as_str().unwrap().starts_with("/api/chats/"));
    }

    // 2. External referenced PNG is readable via both /files/read and /files/raw
    let ext_read = client
        .get(format!("{base}/api/chats/{}/files/read", chat.id))
        .query(&[("path", ext_png.to_string_lossy().as_ref())])
        .send()
        .await
        .unwrap();
    assert_eq!(ext_read.status(), 200);
    let ext_json: Value = ext_read.json().await.unwrap();
    assert_eq!(ext_json["viewer_kind"], "image");
    assert_eq!(ext_json["outside_workspace"], true);

    // 3. Raw endpoint supports HTTP Range (206 Partial Content) for media seeking
    let range_resp = client
        .get(format!("{base}/api/chats/{}/files/raw", chat.id))
        .query(&[("path", "assets/clip.mp4")])
        .header("Range", "bytes=4-9")
        .send()
        .await
        .unwrap();
    assert_eq!(range_resp.status(), 206);
    assert_eq!(
        range_resp.headers().get("content-range").unwrap(),
        "bytes 4-9/20"
    );
    assert_eq!(range_resp.headers().get("content-type").unwrap(), "video/mp4");
    assert_eq!(range_resp.bytes().await.unwrap().as_ref(), b"456789");

    // 4. HTML raw response stays sandboxed and forces attachment download
    let html_raw = client
        .get(format!("{base}/api/chats/{}/files/raw", chat.id))
        .query(&[("path", "preview.html")])
        .send()
        .await
        .unwrap();
    assert_eq!(html_raw.status(), 200);
    let html_raw_csp = html_raw
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(html_raw_csp.contains("sandbox"));
    assert!(!html_raw_csp.contains("allow-scripts"));
    assert!(html_raw
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("attachment"));

    // 4b. HTML interactive preview (?preview=1) serves inline with scripts enabled and no sandbox
    // restriction that breaks localStorage in interactive mockups.
    let html_preview = client
        .get(format!("{base}/api/chats/{}/files/raw", chat.id))
        .query(&[("path", "preview.html"), ("preview", "1")])
        .send()
        .await
        .unwrap();
    assert_eq!(html_preview.status(), 200);
    let html_preview_csp = html_preview
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(html_preview_csp.contains("script-src 'unsafe-inline'"));
    assert!(!html_preview_csp.contains("sandbox"));
    assert!(html_preview
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("inline"));

    // 5. PDF raw response serves inline without sandbox so browser PDF viewer renders it
    let pdf_raw = client
        .get(format!("{base}/api/chats/{}/files/raw", chat.id))
        .query(&[("path", "report.pdf")])
        .send()
        .await
        .unwrap();
    assert_eq!(pdf_raw.status(), 200);
    assert_eq!(pdf_raw.headers().get("content-type").unwrap(), "application/pdf");
    assert!(pdf_raw
        .headers()
        .get("content-disposition")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("inline"));
    assert!(!pdf_raw
        .headers()
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("sandbox"));

    // 6. Security: sensitive files, traversal, and unreferenced external files return 403
    for blocked in [
        ".env",
        "private.key",
        "../../../etc/passwd",
        ext_secret_rs.to_string_lossy().as_ref(),
        ext_env.to_string_lossy().as_ref(),
    ] {
        let r = client
            .get(format!("{base}/api/chats/{}/files/read", chat.id))
            .query(&[("path", blocked)])
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 403, "expected 403 on /files/read for {blocked}");

        let raw_r = client
            .get(format!("{base}/api/chats/{}/files/raw", chat.id))
            .query(&[("path", blocked)])
            .send()
            .await
            .unwrap();
        assert_eq!(raw_r.status(), 403, "expected 403 on /files/raw for {blocked}");
    }

    // 7. Inline comments work on workspace code files, but still reject binary & .env
    let ok_comment = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": "src/main.rs",
            "line_start": 2,
            "line_end": 2,
            "body": "Use structured logging here"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_comment.status(), 201);

    let bad_bin_comment = client
        .post(format!("{base}/api/chats/{}/doc-comments", chat.id))
        .json(&json!({
            "file_path": "assets/shot.png",
            "body": "Cannot comment on binary"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_bin_comment.status(), 403);

    let _ = std::fs::remove_dir_all(&workspace);
    let _ = std::fs::remove_dir_all(&outside);
    server_handle.abort();
}

#[tokio::test]
async fn test_chat_manual_rename_locks_title_and_divergence_dismissal_http_e2e() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let chat = state
        .db
        .create_chat(CreateChatReq::default())
        .unwrap();
    assert!(!chat.title_locked);

    // 1. Background auto-evaluation updates title while unlocked
    let auto_updated = state
        .db
        .apply_chat_evaluation(&chat.id, Some("Improving footer UX"), None)
        .unwrap()
        .expect("auto-title should update");
    assert_eq!(auto_updated.title, "Improving footer UX");

    // 2. Manual rename via PATCH /api/chats/{id} automatically locks the title
    let patch_resp = client
        .patch(format!("{base}/api/chats/{}", chat.id))
        .json(&json!({ "title": "Footer polish Q4" }))
        .send()
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), 200);
    let patched: Value = patch_resp.json().await.unwrap();
    assert_eq!(patched["title"], "Footer polish Q4");
    assert_eq!(patched["title_locked"], true);

    // 3. Subsequent auto-evaluation cannot overwrite manual title, but CAN surface topic divergence
    let div = crate::models::TopicDivergenceSuggestion {
        suggested_title: "Adding cancellation to dashboard".into(),
        reason: "Shifted from footer polish to billing cancellation.".into(),
        message_id: "msg-div-1".into(),
        detected_at: "2026-12-16T17:40:00Z".into(),
    };
    let after_eval = state
        .db
        .apply_chat_evaluation(
            &chat.id,
            Some("Adding cancellation to dashboard"),
            Some(div),
        )
        .unwrap()
        .expect("divergence should still apply");
    assert_eq!(after_eval.title, "Footer polish Q4");
    assert_eq!(
        after_eval.topic_divergence.as_ref().unwrap().suggested_title,
        "Adding cancellation to dashboard"
    );

    // 4. Dismissing divergence via PATCH /api/chats/{id} clears it
    let dismiss_resp = client
        .patch(format!("{base}/api/chats/{}", chat.id))
        .json(&json!({ "dismiss_topic_divergence": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(dismiss_resp.status(), 200);
    let dismissed: Value = dismiss_resp.json().await.unwrap();
    assert!(dismissed["topic_divergence"].is_null());

    server_handle.abort();
}

#[tokio::test]
async fn test_mcp_crud_and_acp_passthrough_reloads_on_change_e2e() {
    let (addr, state, server_handle) = spawn_test_server("").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // 1. Add stdio MCP server via POST /api/mcp
    let create_resp = client
        .post(format!("{base}/api/mcp"))
        .json(&json!({
            "id": "fs-tools",
            "name": "Filesystem Tools",
            "transport": "stdio",
            "command": "/bin/echo",
            "args": ["ok"],
            "env": { "MODE": "ro" },
            "enabled": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_resp.status(), 201);

    // 2. Import an HTTP MCP server via POST /api/mcp/import
    let imp_resp = client
        .post(format!("{base}/api/mcp/import"))
        .json(&json!({
            "mcpServers": {
                "remote-docs": {
                    "type": "http",
                    "url": "https://docs.example.com/mcp",
                    "headers": { "X-Key": "abc" }
                }
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(imp_resp.status(), 201);
    let imp_body: Value = imp_resp.json().await.unwrap();
    assert_eq!(imp_body["count"], 1);

    // 3. List via GET /api/mcp
    let list: Vec<Value> = client
        .get(format!("{base}/api/mcp"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list.len(), 2);

    // 4. Run ACP turn 1 -> mock ACP echoes received mcpServers
    let chat = state.db.create_chat(CreateChatReq::default()).unwrap();
    let settings = state.db.get_settings().unwrap_or_default();
    let (tx1, mut rx1) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx1, cancel_rx1) = oneshot::channel::<()>();
    state
        .acp_manager
        .stream_turn(
            AcpTurnRequest {
                chat_id: chat.id.clone(),
                agent_id: "mock".into(),
                model: Some("mock-default".into()),
                project: None,
                workspace_override: None,
                branch: None,
                history: vec![mock_user_message("m1", &chat.id, "echo-mcp")],
                context_block: String::new(),
                settings: settings.clone(),
                attachments_dir: state.db.attachments_dir.clone(),
            },
            tx1,
            cancel_rx1,
        )
        .await
        .expect("turn 1 should succeed");
    let mut out1 = String::new();
    while let Some(ev) = rx1.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out1.push_str(&t);
        }
    }
    assert!(out1.contains("fs-tools"), "turn 1 missing fs-tools: {out1}");
    assert!(
        out1.contains("remote-docs"),
        "turn 1 missing remote-docs: {out1}"
    );

    // 5. Disable remote-docs via PATCH /api/mcp/remote-docs -> next turn recycles live session
    //    and resumes with updated mcpServers list!
    let patch_resp = client
        .patch(format!("{base}/api/mcp/remote-docs"))
        .json(&json!({ "enabled": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(patch_resp.status(), 200);

    let (tx2, mut rx2) = mpsc::channel::<AcpStreamEvent>(64);
    let (_cancel_tx2, cancel_rx2) = oneshot::channel::<()>();
    state
        .acp_manager
        .stream_turn(
            AcpTurnRequest {
                chat_id: chat.id.clone(),
                agent_id: "mock".into(),
                model: Some("mock-default".into()),
                project: None,
                workspace_override: None,
                branch: None,
                history: vec![
                    mock_user_message("m1", &chat.id, "echo-mcp"),
                    mock_user_message("m2", &chat.id, "echo-mcp"),
                ],
                context_block: String::new(),
                settings,
                attachments_dir: state.db.attachments_dir.clone(),
            },
            tx2,
            cancel_rx2,
        )
        .await
        .expect("turn 2 should succeed");
    let mut out2 = String::new();
    while let Some(ev) = rx2.recv().await {
        if let AcpStreamEvent::Delta(t) = ev {
            out2.push_str(&t);
        }
    }
    assert!(out2.contains("fs-tools"), "turn 2 missing fs-tools: {out2}");
    assert!(
        !out2.contains("remote-docs"),
        "turn 2 should omit disabled remote-docs after live reload: {out2}"
    );

    // 6. Delete via DELETE /api/mcp/fs-tools
    let del_resp = client
        .delete(format!("{base}/api/mcp/fs-tools"))
        .send()
        .await
        .unwrap();
    assert_eq!(del_resp.status(), 200);

    server_handle.abort();
}

#[tokio::test]
async fn test_bot_inbox_chat_lifecycle_and_ws_e2e() {
    let (addr, state, server_handle) = spawn_test_server("ui-secret").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();
    let mut events_rx = state.events.subscribe();

    // 1. Invalid inbox_state on POST /api/chats -> 400 Bad Request
    let bad_create = client
        .post(format!("{base}/api/chats"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "title": "Bad Inbox",
            "inbox_state": "invalid_state"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_create.status(), 400);

    // 2. Create a regular chat, a pending inbox chat, and an archived pending inbox chat
    let regular_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth("ui-secret")
        .json(&json!({ "title": "Regular Chat" }))
        .send()
        .await
        .unwrap();
    assert_eq!(regular_resp.status(), 201);
    let regular_chat: Value = regular_resp.json().await.unwrap();
    let regular_id = regular_chat["id"].as_str().unwrap().to_string();
    assert!(regular_chat["inbox_state"].is_null());

    let inbox_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "title": "ENG-99 Spec Prep",
            "inbox_state": "pending",
            "inbox_badge": "Prepping",
            "inbox_summary": "Drafting spec from PM GrokBot"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(inbox_resp.status(), 201);
    let inbox_chat: Value = inbox_resp.json().await.unwrap();
    let inbox_id = inbox_chat["id"].as_str().unwrap().to_string();
    assert_eq!(inbox_chat["inbox_state"], "pending");
    assert_eq!(inbox_chat["inbox_badge"], "Prepping");
    assert_eq!(inbox_chat["inbox_summary"], "Drafting spec from PM GrokBot");

    // Verify ServerEvent::ChatUpdated broadcast on POST /api/chats includes inbox fields
    let mut saw_create_ws = false;
    while let Ok(ev) = events_rx.try_recv() {
        if let ServerEvent::ChatUpdated(c) = ev {
            if c.id == inbox_id
                && c.inbox_state.as_deref() == Some("pending")
                && c.inbox_badge.as_deref() == Some("Prepping")
            {
                saw_create_ws = true;
            }
        }
    }
    assert!(saw_create_ws, "POST /api/chats must broadcast ChatUpdated with inbox fields");

    let archived_inbox_resp = client
        .post(format!("{base}/api/chats"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "title": "Archived Pending",
            "inbox_state": "pending",
            "inbox_badge": "Suggested"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(archived_inbox_resp.status(), 201);
    let archived_inbox_id = archived_inbox_resp.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let archive_patch = client
        .patch(format!("{base}/api/chats/{archived_inbox_id}"))
        .bearer_auth("ui-secret")
        .json(&json!({ "archived": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(archive_patch.status(), 200);

    // 3. GET /api/chats?inbox=true returns ONLY non-archived pending inbox chats
    let inbox_list: Vec<Value> = client
        .get(format!("{base}/api/chats?inbox=true"))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(inbox_list.len(), 1);
    assert_eq!(inbox_list[0]["id"], inbox_id);

    let all_list: Vec<Value> = client
        .get(format!("{base}/api/chats"))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(all_list.len(), 3);

    // 4. PATCH /api/chats/{id} updates badge & summary while preserving inbox_state and broadcasting WS
    while events_rx.try_recv().is_ok() {}
    let patch_badge = client
        .patch(format!("{base}/api/chats/{inbox_id}"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "inbox_badge": "Spec ready",
            "inbox_summary": "Spec drafted and verified"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(patch_badge.status(), 200);
    let patched: Value = patch_badge.json().await.unwrap();
    assert_eq!(patched["inbox_state"], "pending");
    assert_eq!(patched["inbox_badge"], "Spec ready");
    assert_eq!(patched["inbox_summary"], "Spec drafted and verified");

    let mut saw_patch_ws = false;
    while let Ok(ev) = events_rx.try_recv() {
        if let ServerEvent::ChatUpdated(c) = ev {
            if c.id == inbox_id
                && c.inbox_state.as_deref() == Some("pending")
                && c.inbox_badge.as_deref() == Some("Spec ready")
                && c.inbox_summary.as_deref() == Some("Spec drafted and verified")
            {
                saw_patch_ws = true;
            }
        }
    }
    assert!(
        saw_patch_ws,
        "PATCH /api/chats/{{id}} must broadcast ChatUpdated with updated inbox fields"
    );

    // 5. Invalid inbox_state on PATCH -> 400 Bad Request
    let bad_patch = client
        .patch(format!("{base}/api/chats/{inbox_id}"))
        .bearer_auth("ui-secret")
        .json(&json!({ "inbox_state": "nope" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_patch.status(), 400);

    // 6. Accept and clear badge/summary via null and empty string
    let accept_resp = client
        .patch(format!("{base}/api/chats/{inbox_id}"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "inbox_state": "accepted",
            "inbox_badge": null,
            "inbox_summary": ""
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(accept_resp.status(), 200);
    let accepted: Value = accept_resp.json().await.unwrap();
    assert_eq!(accepted["inbox_state"], "accepted");
    assert!(accepted["inbox_badge"].is_null());
    assert!(accepted["inbox_summary"].is_null());

    // Now GET /api/chats?inbox=true is empty
    let empty_inbox: Vec<Value> = client
        .get(format!("{base}/api/chats?inbox=true"))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(empty_inbox.is_empty());

    // Clear inbox_state with explicit null
    let clear_resp = client
        .patch(format!("{base}/api/chats/{inbox_id}"))
        .bearer_auth("ui-secret")
        .json(&json!({ "inbox_state": null }))
        .send()
        .await
        .unwrap();
    assert_eq!(clear_resp.status(), 200);
    let cleared: Value = clear_resp.json().await.unwrap();
    assert!(cleared["inbox_state"].is_null());

    // 7. AgentSession ownership & field restrictions on PATCH /api/chats/{id}
    let agent_a = state.session_tokens.mint("team:pm", "claude", "/tmp");
    let agent_b = state.session_tokens.mint("team:eng", "claude", "/tmp");

    let bot_create = client
        .post(format!("{base}/api/chats"))
        .bearer_auth(&agent_a.token)
        .json(&json!({
            "title": "Bot Prep Thread",
            "inbox_state": "pending",
            "inbox_badge": "Prepping",
            "inbox_summary": "Checking PM GrokBot"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bot_create.status(), 201);
    let bot_chat_id = bot_create.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Agent A CAN update inbox badge/summary on its own chat
    let bot_update = client
        .patch(format!("{base}/api/chats/{bot_chat_id}"))
        .bearer_auth(&agent_a.token)
        .json(&json!({
            "inbox_badge": "Spec ready",
            "inbox_summary": "Ready for pickup"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bot_update.status(), 200);
    let bot_updated: Value = bot_update.json().await.unwrap();
    assert_eq!(bot_updated["inbox_badge"], "Spec ready");

    // Agent A CANNOT mutate workspace/project/branch settings via PATCH
    let bot_wt_attempt = client
        .patch(format!("{base}/api/chats/{bot_chat_id}"))
        .bearer_auth(&agent_a.token)
        .json(&json!({ "worktree_path": "/etc" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bot_wt_attempt.status(), 403);

    // Agent B CANNOT PATCH Agent A's chat or UI's chat
    for cid in [&bot_chat_id, &regular_id] {
        let other_patch = client
            .patch(format!("{base}/api/chats/{cid}"))
            .bearer_auth(&agent_b.token)
            .json(&json!({ "inbox_badge": "Hijacked" }))
            .send()
            .await
            .unwrap();
        assert_eq!(other_patch.status(), 403);
    }

    server_handle.abort();
}

#[tokio::test]
async fn test_ui_state_and_command_bridge_e2e() {
    let (addr, state, server_handle) = spawn_test_server("ui-secret").await;
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();
    let mut events_rx = state.events.subscribe();

    // 1. Initial GET /api/ui/state returns empty default snapshot
    let initial: Value = client
        .get(format!("{base}/api/ui/state"))
        .bearer_auth("ui-secret")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(initial["workspace_view"].is_null());
    assert!(initial["active_chat_id"].is_null());
    assert!(initial["updated_at"].is_null());

    // 2. POST /api/ui/state updates snapshot and auto-fills RFC3339 updated_at when omitted
    let post_resp = client
        .post(format!("{base}/api/ui/state"))
        .bearer_auth("ui-secret")
        .json(&json!({
            "workspace_view": "chat",
            "sidebar_tab": "chats",
            "active_chat_id": "chat-42",
            "split_chat_id": null,
            "active_drawer": "diff",
            "active_clank_id": null
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(post_resp.status(), 200);
    let posted: Value = post_resp.json().await.unwrap();
    assert_eq!(posted["workspace_view"], "chat");
    assert_eq!(posted["sidebar_tab"], "chats");
    assert_eq!(posted["active_chat_id"], "chat-42");
    assert_eq!(posted["active_drawer"], "diff");
    let ts = posted["updated_at"].as_str().expect("updated_at must be set");
    assert!(
        chrono::DateTime::parse_from_rfc3339(ts).is_ok(),
        "updated_at must be valid RFC3339, got: {ts}"
    );

    // 3. GET /api/ui/state returns the persisted snapshot for both UI and AgentSession
    let agent = state.session_tokens.mint("team:pm", "claude", "/tmp");
    let got_agent: Value = client
        .get(format!("{base}/api/ui/state"))
        .bearer_auth(&agent.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(got_agent["active_chat_id"], "chat-42");
    assert_eq!(got_agent["updated_at"], ts);

    // AgentSession CANNOT POST /api/ui/state
    let agent_post_state = client
        .post(format!("{base}/api/ui/state"))
        .bearer_auth(&agent.token)
        .json(&json!({ "workspace_view": "team" }))
        .send()
        .await
        .unwrap();
    assert_eq!(agent_post_state.status(), 403);

    // 4. Non-team coding chat agent CANNOT POST /api/ui/command (403)
    let coding_agent = state.session_tokens.mint("chat-999", "claude", "/tmp");
    let coding_cmd = client
        .post(format!("{base}/api/ui/command"))
        .bearer_auth(&coding_agent.token)
        .json(&json!({
            "action": "toast",
            "message": "Injected phishing toast",
            "tone": "error"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(coding_cmd.status(), 403);

    // 5. POST /api/ui/command validates action, target, drawer, tone, and message length (400)
    let too_long_msg = "x".repeat(501);
    for bad_payload in [
        json!({ "action": "   " }),
        json!({ "action": "focus_sidebar" }),
        json!({ "action": "exec" }),
        json!({ "action": "open" }),
        json!({ "action": "open", "target": "settings" }),
        json!({ "action": "open", "target": "chat", "drawer": "evil" }),
        json!({ "action": "toast" }),
        json!({ "action": "toast", "message": "   " }),
        json!({ "action": "toast", "message": "ok", "tone": "critical" }),
        json!({ "action": "toast", "message": too_long_msg, "tone": "info" }),
    ] {
        let bad_cmd = client
            .post(format!("{base}/api/ui/command"))
            .bearer_auth("ui-secret")
            .json(&bad_payload)
            .send()
            .await
            .unwrap();
        assert_eq!(
            bad_cmd.status(),
            400,
            "expected 400 for invalid ui command payload: {bad_payload}"
        );
    }

    // 6. POST /api/ui/command (via team:<pid> persona session) broadcasts exact ui_command WS frame
    let cmd_resp = client
        .post(format!("{base}/api/ui/command"))
        .bearer_auth(&agent.token)
        .json(&json!({
            "action": "open",
            "target": "chat",
            "id": "chat-42",
            "drawer": "diff"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(cmd_resp.status(), 200);
    let cmd_body: Value = cmd_resp.json().await.unwrap();
    assert_eq!(cmd_body["ok"], true);
    assert_eq!(cmd_body["command"]["action"], "open");
    assert_eq!(cmd_body["command"]["target"], "chat");
    assert_eq!(cmd_body["command"]["id"], "chat-42");
    assert_eq!(cmd_body["command"]["drawer"], "diff");

    let mut saw_ui_cmd_ws = false;
    while let Ok(ev) = events_rx.try_recv() {
        if let ServerEvent::UiCommand(ref cmd) = ev {
            if cmd.action == "open" && cmd.id.as_deref() == Some("chat-42") {
                let wire: Value = serde_json::from_str(&ev.to_ws_json().unwrap()).unwrap();
                assert_eq!(wire["type"], "ui_command");
                assert_eq!(wire["command"]["action"], "open");
                assert_eq!(wire["command"]["target"], "chat");
                assert_eq!(wire["command"]["id"], "chat-42");
                assert_eq!(wire["command"]["drawer"], "diff");
                saw_ui_cmd_ws = true;
            }
        }
    }
    assert!(saw_ui_cmd_ws, "POST /api/ui/command must broadcast ServerEvent::UiCommand");

    // 6. POST /api/ui/command for toast
    let toast_resp = client
        .post(format!("{base}/api/ui/command"))
        .bearer_auth(&agent.token)
        .json(&json!({
            "action": "toast",
            "message": "Spec ready in Bot Inbox",
            "tone": "success"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(toast_resp.status(), 200);
    let toast_body: Value = toast_resp.json().await.unwrap();
    assert_eq!(toast_body["ok"], true);
    assert_eq!(toast_body["command"]["action"], "toast");
    assert_eq!(toast_body["command"]["message"], "Spec ready in Bot Inbox");
    assert_eq!(toast_body["command"]["tone"], "success");

    server_handle.abort();
}
