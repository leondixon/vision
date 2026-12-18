use crate::acp_manager::{AcpSessionManager, AcpStreamEvent, AcpTurnRequest, SessionTokenInfo, SessionTokenStore};
use crate::agent_registry::AgentRegistry;
use crate::agent_updates::{AgentUpdateService, UpdateAgentsReq, UpdateAgentsResponse};
use crate::approval_gate::{ApprovalGate, ApprovalOutcome};
use crate::change_guide;
use crate::chat_title::ChatTitleCoordinator;
use crate::db::Database;
use crate::external_integrations::{
    BrowserCaptureReq, ExternalIntegrations, LinearCommentReq, LinearUpdateReq, SlackPostReq,
};
use crate::git_diff;
use crate::grok_bot::GrokBotManager;
use crate::integrations;
use crate::markdown_files::{self, ReadMarkdownError};
use crate::mcp_registry::{McpRegistry, UpsertMcpServerReq};
use crate::mcp_sign_in::McpSignIns;
use crate::models::*;
use crate::swarm::engine::SwarmInstance;
use crate::swarm::SwarmManager;
use crate::terminal::{CreateTerminalReq, TerminalManager};
use crate::ws::{self, EventHub, ServerEvent};
use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Extension, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, patch, post, put},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use futures_util::stream::Stream;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum AuthContext {
    UiClient,
    AgentSession(SessionTokenInfo),
}

pub struct ActiveStreamEntry {
    pub stream_id: String,
    pub cancel_tx: Option<oneshot::Sender<()>>,
    pub snapshot: ActiveStreamSnapshot,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub active_streams: Arc<Mutex<HashMap<String, ActiveStreamEntry>>>,
    pub agents: AgentRegistry,
    pub mcp: McpRegistry,
    pub mcp_sign_ins: McpSignIns,
    pub agent_updates: AgentUpdateService,
    pub acp_manager: AcpSessionManager,
    pub events: EventHub,
    pub session_tokens: SessionTokenStore,
    pub external: ExternalIntegrations,
    pub approval_gate: ApprovalGate,
    pub swarms: SwarmManager,
    pub team: crate::team::runner::TeamRunner,
    pub grok_bot: GrokBotManager,
    pub terminals: TerminalManager,
    pub chat_title: ChatTitleCoordinator,
    pub ui_state: Arc<RwLock<UiStateSnapshot>>,
    pub data_dir: PathBuf,
    pub port: u16,
}

impl AppState {
    #[cfg(test)]
    pub fn new(db: Database, agents: AgentRegistry, port: u16) -> Self {
        let tmp_dir = std::env::temp_dir().join(format!("clankers-swarms-{}", Uuid::new_v4()));
        Self::new_with_data_dir(db, agents, tmp_dir, port)
    }

    pub fn new_with_data_dir(
        db: Database,
        agents: AgentRegistry,
        data_dir: PathBuf,
        port: u16,
    ) -> Self {
        let events = EventHub::new();
        let session_tokens = SessionTokenStore::new();
        let mcp = McpRegistry::open(&data_dir).expect("Failed to initialize McpRegistry");
        let acp_manager = AcpSessionManager::new(
            db.clone(),
            agents.clone(),
            mcp.clone(),
            session_tokens.clone(),
            events.clone(),
            port,
        );
        let mcp_sign_ins = McpSignIns::new(agents.clone(), mcp.clone());
        let external = ExternalIntegrations::with_data_dir(data_dir.clone());
        let approval_gate = ApprovalGate::new();
        let swarms = SwarmManager::new(
            data_dir.clone(),
            port,
            events.clone(),
            session_tokens.clone(),
            db.clone(),
            agents.clone(),
            mcp.clone(),
        );
        let team = crate::team::runner::TeamRunner::with_data_dir(&data_dir);
        let grok_bot =
            GrokBotManager::with_data_dir(&data_dir).expect("Failed to initialize GrokBotManager");
        let terminals = TerminalManager::new(events.clone());
        let agent_updates = AgentUpdateService::new();
        let chat_title = ChatTitleCoordinator::new();
        Self {
            db,
            active_streams: Arc::new(Mutex::new(HashMap::new())),
            agents,
            mcp,
            mcp_sign_ins,
            agent_updates,
            acp_manager,
            events,
            session_tokens,
            external,
            approval_gate,
            swarms,
            team,
            grok_bot,
            terminals,
            chat_title,
            ui_state: Arc::new(RwLock::new(UiStateSnapshot::default())),
            data_dir,
            port,
        }
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/dev/prepare-reload", post(prepare_dev_reload))
        .route("/api/ws", get(ws::ws_handler))
        .route("/api/streams", get(list_active_streams))
        // Agents
        .route("/api/agents", get(list_agents).post(create_agent))
        .route(
            "/api/agents/updates",
            get(get_agent_updates).post(run_agent_updates),
        )
        .route(
            "/api/agents/{id}",
            patch(update_agent).delete(delete_agent),
        )
        // MCP Servers
        .route("/api/mcp", get(list_mcp_servers).post(create_mcp_server))
        .route("/api/mcp/import", post(import_mcp_servers))
        .route("/api/mcp/discover", get(discover_mcp_servers))
        .route("/api/mcp/sign-in", get(get_mcp_sign_ins))
        .route("/api/mcp/sign-in/check", post(check_mcp_sign_ins))
        .route("/api/mcp/sign-in/start", post(start_mcp_sign_in))
        .route("/api/mcp/sign-in/skip", post(skip_mcp_sign_in))
        .route(
            "/api/workspace-trust",
            get(list_workspace_trust).put(set_workspace_trust),
        )
        .route("/api/workspace-trust/check", get(check_workspace_trust))
        .route(
            "/api/mcp/{id}",
            patch(update_mcp_server).delete(delete_mcp_server),
        )
        // Permissions & Approvals
        .route("/api/permissions", get(list_permissions))
        .route("/api/permissions/{id}/respond", post(respond_permission))
        .route("/api/approvals", get(list_approvals))
        .route("/api/approvals/{id}/respond", post(respond_approval))
        // Chats, Messages, Diff & Handoff
        .route("/api/chats", get(list_chats).post(create_chat))
        .route("/api/chats/git-status", get(get_chats_git_status))
        .route(
            "/api/chats/{id}",
            get(get_chat).patch(update_chat).delete(delete_chat),
        )
        .route("/api/chats/{id}/diff", get(get_chat_diff))
        .route("/api/chats/{id}/markdown-files", get(list_chat_markdown_files))
        .route(
            "/api/chats/{id}/markdown-files/read",
            get(read_chat_markdown_file),
        )
        .route("/api/chats/{id}/files/read", get(read_chat_file))
        .route("/api/chats/{id}/files/raw", get(serve_chat_file_raw))
        .route(
            "/api/chats/{id}/doc-comments",
            get(list_doc_comments).post(create_doc_comment),
        )
        .route(
            "/api/chats/{id}/doc-comments/mark-sent",
            post(mark_doc_comments_sent),
        )
        .route(
            "/api/doc-comments/{comment_id}",
            patch(update_doc_comment).delete(delete_doc_comment),
        )
        .route("/api/chats/{id}/guide", get(get_chat_guide))
        .route("/api/chats/{id}/guide/generate", post(generate_chat_guide))
        .route("/api/chats/{id}/guide/reviewed", put(update_chat_guide_reviewed))
        .route("/api/chats/{id}/handoff/preview", post(preview_handoff))
        .route("/api/chats/{id}/handoff", post(execute_handoff))
        .route(
            "/api/chats/{id}/messages",
            get(list_messages)
                .post(send_chat_message)
                .delete(clear_chat_messages),
        )
        .route("/api/chats/{id}/messages/stream", post(stream_chat_message))
        .route(
            "/api/chats/{id}/messages/regenerate/stream",
            post(regenerate_chat_message),
        )
        .route("/api/chats/{id}/stop", post(stop_chat_stream))
        .route("/api/chats/{id}/context/reset", post(reset_chat_context))
        .route(
            "/api/messages/{id}",
            patch(update_message).delete(delete_message),
        )
        // Attachments
        .route(
            "/api/attachments",
            post(upload_attachment).layer(DefaultBodyLimit::max(36 * 1024 * 1024)),
        )
        .route(
            "/api/attachments/raw",
            post(upload_attachment_raw)
                .layer(DefaultBodyLimit::max(MAX_ATTACHMENT_BYTES + 64 * 1024)),
        )
        .route(
            "/api/attachments/{filename}",
            get(serve_attachment).delete(delete_attachment),
        )
        // Projects
        .route("/api/projects", get(list_projects).post(create_project))
        .route(
            "/api/projects/{id}",
            get(get_project)
                .patch(update_project)
                .delete(delete_project),
        )
        .route(
            "/api/projects/{id}/git/branches",
            get(get_project_git_branches),
        )
        .route(
            "/api/projects/{id}/artifact-hint",
            get(get_project_artifact_hint),
        )
        // Claude Desktop Handoffs
        .route(
            "/api/claude-desktop-handoffs",
            get(list_claude_desktop_handoffs).post(create_claude_desktop_handoff),
        )
        .route(
            "/api/claude-desktop-handoffs/{id}",
            patch(update_claude_desktop_handoff).delete(delete_claude_desktop_handoff),
        )
        // Settings, Search & Skills
        .route("/api/settings", get(get_settings).patch(patch_settings))
        .route("/api/search", get(search))
        .route("/api/skills", get(list_skills))
        // Provider Integrations (Antigravity & Claude Code)
        .route("/api/integrations/status", get(integrations_status))
        .route("/api/setup/status", get(setup_status))
        .route("/api/setup/{id}/install", post(setup_install))
        .route("/api/setup/{id}/sign-in", post(setup_sign_in))
        .route("/api/integrations/models", get(integrations_models))
        .route("/api/integrations/test", post(test_integration))
        .route("/api/integrations/antigravity/usage", get(antigravity_usage))
        .route("/api/integrations/claude/usage", get(claude_usage))
        // External Integrations (Linear, Slack, Browser)
        .route(
            "/api/integrations/external/status",
            get(external_integrations_status),
        )
        .route("/api/integrations/linear/issues", get(list_linear_issues))
        .route(
            "/api/integrations/linear/issues/{id}",
            get(get_linear_issue).patch(update_linear_issue),
        )
        .route(
            "/api/integrations/linear/issues/{id}/comments",
            post(add_linear_comment),
        )
        .route("/api/integrations/slack/channels", get(list_slack_channels))
        .route(
            "/api/integrations/slack/channels/{channel}/history",
            get(get_slack_history),
        )
        .route("/api/integrations/slack/messages", post(post_slack_message))
        .route(
            "/api/integrations/browser/capture",
            post(capture_browser_screenshot),
        )
        .route(
            "/api/integrations/browser/install",
            post(install_browser_playwright),
        )
        .route(
            "/api/integrations/browser/screenshots",
            get(list_browser_screenshots),
        )
        // UI State & Command Bridge
        .route("/api/ui/state", get(get_ui_state).post(post_ui_state))
        .route("/api/ui/command", post(post_ui_command))
        // Interactive PTY Terminals
        .route("/api/terminals", get(list_terminals).post(create_terminal))
        .route("/api/terminals/{id}", axum::routing::delete(delete_terminal))
        .route("/api/terminals/{id}/buffer", get(get_terminal_buffer))
        .route("/api/terminals/{id}/input", post(write_terminal_input))
        .route("/api/terminals/{id}/resize", post(resize_terminal))
        .merge(crate::swarm::routes::swarm_router())
        .merge(crate::team::routes::team_router())
        .merge(crate::grok_bot::grok_bot_router())
        .merge(crate::work::work_router())
        .with_state(state)
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn derive_chat_title(content: &str, attachments: &[Attachment]) -> String {
    let first_line = content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let raw = if !first_line.is_empty() {
        first_line.to_string()
    } else if let Some(first_att) = attachments.first() {
        first_att.original_name.clone()
    } else {
        return "New Chat".to_string();
    };
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= 56 {
        raw
    } else {
        let mut s: String = chars[..55].iter().collect();
        s.push('…');
        s
    }
}

fn resolve_chat_workspace(state: &AppState, chat: &Chat, settings: &AppSettings) -> PathBuf {
    if let Some(wt) = chat.worktree_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let wt_path = std::path::Path::new(wt);
        if wt_path.is_dir() {
            return wt_path.to_path_buf();
        }
    }
    resolve_project_workspace(state, chat.project_id.as_deref(), settings)
}

fn resolve_project_workspace(
    state: &AppState,
    project_id: Option<&str>,
    settings: &AppSettings,
) -> PathBuf {
    if let Some(pid) = project_id {
        if let Ok(Some(proj)) = state.db.get_project(pid) {
            let p = proj.path.trim();
            if !p.is_empty() && std::path::Path::new(p).is_dir() {
                return PathBuf::from(p);
            }
        }
    }
    let cfg_dir = settings.antigravity_working_dir.trim();
    if !cfg_dir.is_empty() && std::path::Path::new(cfg_dir).is_dir() {
        return PathBuf::from(cfg_dir);
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "service": "clankers-backend" }))
}

// ============================================================================
// Agents Registry
// ============================================================================

async fn list_agents(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let mut list = state.agents.list_with_status(&settings);
    if matches!(auth_ext, Some(Extension(AuthContext::AgentSession(_)))) {
        for view in &mut list {
            for val in view.config.env.values_mut() {
                val.clear();
            }
        }
    }
    Json(list).into_response()
}

#[derive(Debug, Deserialize, Default)]
struct AgentUpdatesQuery {
    #[serde(default)]
    refresh: bool,
}

async fn get_agent_updates(
    State(state): State<AppState>,
    Query(q): Query<AgentUpdatesQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let status = state
        .agent_updates
        .check_updates(&state.agents, &settings, q.refresh)
        .await;
    Json(status).into_response()
}

async fn run_agent_updates(
    State(state): State<AppState>,
    payload: Option<Json<UpdateAgentsReq>>,
) -> Response {
    let req = payload.map(|Json(r)| r).unwrap_or_default();
    let settings = state.db.get_settings().unwrap_or_default();
    let (outcomes, updated_ids, status) = state
        .agent_updates
        .run_updates(&state.agents, &settings, &req.agent_ids)
        .await;

    for id in &updated_ids {
        let _ = state.acp_manager.evict_idle_agent_sessions(id).await;
        if id == "agy" {
            let _ = integrations::evict_idle_acp_workers().await;
        }
    }

    Json(UpdateAgentsResponse { outcomes, status }).into_response()
}

async fn create_agent(
    State(state): State<AppState>,
    Json(req): Json<UpsertAgentReq>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match state.agents.upsert(req) {
        Ok(cfg) => {
            let resolved = AgentRegistry::resolve_command(&cfg, &settings);
            let available = cfg.enabled && resolved.is_some();
            let view = AgentStatusView {
                config: cfg,
                available,
                resolved_command: resolved.map(|p| p.to_string_lossy().to_string()),
            };
            (StatusCode::CREATED, Json(view)).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Debug, Deserialize, Default)]
struct PatchAgentReq {
    name: Option<String>,
    description: Option<String>,
    transport: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<HashMap<String, String>>,
    default_model: Option<String>,
    enabled: Option<bool>,
}

async fn update_agent(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(patch): Json<PatchAgentReq>,
) -> Response {
    let Some(existing) = state.agents.get(&id) else {
        return err_resp(StatusCode::NOT_FOUND, format!("Agent '{id}' not found"));
    };
    let merged = UpsertAgentReq {
        id: existing.id,
        name: patch.name.unwrap_or(existing.name),
        description: patch.description.unwrap_or(existing.description),
        transport: patch.transport.unwrap_or(existing.transport),
        command: patch.command.unwrap_or(existing.command),
        args: patch.args.unwrap_or(existing.args),
        env: patch.env.unwrap_or(existing.env),
        default_model: patch.default_model.unwrap_or(existing.default_model),
        enabled: patch.enabled.unwrap_or(existing.enabled),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    match state.agents.upsert(merged) {
        Ok(cfg) => {
            let resolved = AgentRegistry::resolve_command(&cfg, &settings);
            let available = cfg.enabled && resolved.is_some();
            let view = AgentStatusView {
                config: cfg,
                available,
                resolved_command: resolved.map(|p| p.to_string_lossy().to_string()),
            };
            Json(view).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_agent(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.agents.delete(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Agent not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

// ============================================================================
// MCP Servers
// ============================================================================

async fn list_mcp_servers(State(state): State<AppState>) -> Response {
    Json(state.mcp.list()).into_response()
}

async fn create_mcp_server(
    State(state): State<AppState>,
    Json(req): Json<UpsertMcpServerReq>,
) -> Response {
    match state.mcp.upsert(req) {
        Ok(cfg) => (StatusCode::CREATED, Json(cfg)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Debug, Deserialize, Default)]
struct PatchMcpServerReq {
    name: Option<String>,
    description: Option<String>,
    transport: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<HashMap<String, String>>,
    url: Option<String>,
    headers: Option<HashMap<String, String>>,
    enabled: Option<bool>,
}

async fn update_mcp_server(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(patch): Json<PatchMcpServerReq>,
) -> Response {
    let Some(existing) = state.mcp.get(&id) else {
        return err_resp(StatusCode::NOT_FOUND, format!("MCP server '{id}' not found"));
    };
    let merged = UpsertMcpServerReq {
        id: existing.id,
        name: patch.name.unwrap_or(existing.name),
        description: patch.description.unwrap_or(existing.description),
        transport: patch.transport.unwrap_or(existing.transport),
        command: patch.command.unwrap_or(existing.command),
        args: patch.args.unwrap_or(existing.args),
        env: patch.env.unwrap_or(existing.env),
        url: patch.url.unwrap_or(existing.url),
        headers: patch.headers.unwrap_or(existing.headers),
        enabled: patch.enabled.unwrap_or(existing.enabled),
    };
    match state.mcp.upsert(merged) {
        Ok(cfg) => Json(cfg).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_mcp_server(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.mcp.delete(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "MCP server not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn list_workspace_trust(State(state): State<AppState>) -> Response {
    Json(state.mcp.list_workspace_trust()).into_response()
}

#[derive(Deserialize)]
struct SetWorkspaceTrustReq {
    root: String,
    /// `null` forgets the decision so the user is prompted again.
    trusted: Option<bool>,
}

async fn set_workspace_trust(
    State(state): State<AppState>,
    Json(req): Json<SetWorkspaceTrustReq>,
) -> Response {
    match state.mcp.set_workspace_trust(&req.root, req.trusted) {
        Ok(()) => Json(state.mcp.list_workspace_trust()).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct WorkspaceTrustQuery {
    chat_id: Option<String>,
    project_id: Option<String>,
}

/// Resolves the folder a chat (or a new chat in `project_id`) runs in, the same way turns do.
async fn check_workspace_trust(
    State(state): State<AppState>,
    Query(q): Query<WorkspaceTrustQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let chat = match q.chat_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => match state.db.get_chat(id) {
            Ok(Some(chat)) => Some(chat),
            Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        None => None,
    };
    let workspace = match chat {
        Some(chat) => resolve_chat_workspace(&state, &chat, &settings),
        None => resolve_project_workspace(
            &state,
            q.project_id.as_deref().filter(|id| !id.is_empty()),
            &settings,
        ),
    };
    let mcp = state.mcp.clone();
    match tokio::task::spawn_blocking(move || mcp.workspace_trust(&workspace)).await {
        Ok(trust) => Json(trust).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn import_mcp_servers(
    State(state): State<AppState>,
    Json(payload): Json<Value>,
) -> Response {
    match state.mcp.import_json(&payload) {
        Ok(imported) => (
            StatusCode::CREATED,
            Json(json!({
                "count": imported.len(),
                "imported": imported,
                "servers": state.mcp.list(),
            })),
        )
            .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn discover_mcp_servers(State(state): State<AppState>) -> Response {
    let discovered = state.mcp.discover_local();
    Json(discovered).into_response()
}

// ============================================================================
// Permissions & Approvals
// ============================================================================

async fn list_permissions(State(state): State<AppState>) -> Response {
    let pending = state.acp_manager.list_pending_permissions().await;
    Json(pending).into_response()
}

async fn respond_permission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PermissionDecisionReq>,
) -> Response {
    match state.acp_manager.resolve_permission(&id, req).await {
        Ok(perm) => Json(json!({ "ok": true, "permission": perm })).into_response(),
        Err(e) => err_resp(StatusCode::NOT_FOUND, e),
    }
}

#[derive(Deserialize, Default)]
struct ApprovalsQuery {
    #[serde(default)]
    all: bool,
    #[serde(default)]
    status: String,
}

async fn list_approvals(
    State(state): State<AppState>,
    Query(q): Query<ApprovalsQuery>,
) -> Response {
    if q.all || q.status.eq_ignore_ascii_case("all") {
        match state.db.list_approval_records(100) {
            Ok(records) => Json(records).into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        }
    } else {
        let pending = state.approval_gate.list_pending().await;
        Json(pending).into_response()
    }
}

async fn respond_approval(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ApprovalDecisionReq>,
) -> Response {
    match state.approval_gate.resolve(&id, req).await {
        Ok(record) => Json(json!({ "ok": true, "approval": record })).into_response(),
        Err(e) => err_resp(StatusCode::NOT_FOUND, e),
    }
}

// ============================================================================
// Chats, Diff & Handoff
// ============================================================================

#[derive(Debug, Deserialize, Default)]
struct ListChatsQuery {
    #[serde(default)]
    inbox: bool,
}

async fn list_chats(
    State(state): State<AppState>,
    Query(q): Query<ListChatsQuery>,
) -> Response {
    match state.db.list_chats() {
        Ok(mut chats) => {
            if q.inbox {
                chats.retain(|c| !c.archived && c.inbox_state.as_deref() == Some("pending"));
            }
            Json(chats).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_chats_git_status(State(state): State<AppState>) -> Response {
    let chats = match state.db.list_chats() {
        Ok(c) => c,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let projects = match state.db.list_projects() {
        Ok(p) => p,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let push_tool_calls = state
        .db
        .list_chat_git_push_tool_calls()
        .unwrap_or_default();
    let statuses = git_diff::compute_chats_git_status(&chats, &projects, &push_tool_calls).await;
    Json(statuses).into_response()
}

async fn create_chat(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(mut req): Json<CreateChatReq>,
) -> Response {
    let is_agent = matches!(auth_ext, Some(Extension(AuthContext::AgentSession(_))));
    req.created_by = match auth_ext {
        Some(Extension(AuthContext::AgentSession(info))) => Some(info.chat_id),
        _ => None,
    };
    match normalize_and_validate_inbox_state(req.inbox_state.as_deref()) {
        Ok(normalized) => req.inbox_state = normalized,
        Err(msg) => return err_resp(StatusCode::BAD_REQUEST, msg),
    }
    req.inbox_badge = normalize_inbox_badge(req.inbox_badge.as_deref());
    req.inbox_summary = normalize_inbox_summary(req.inbox_summary.as_deref());
    req.inbox_draft_prompt = normalize_inbox_draft_prompt(req.inbox_draft_prompt.as_deref());
    req.inbox_context_items = normalize_inbox_context_items(req.inbox_context_items);
    if is_agent {
        // Prevent agent sessions from pointing chats at arbitrary directories or
        // forging parent/handoff metadata, and never allow switching a repo's
        // primary checkout branch in-place without an isolated worktree.
        req.worktree_path = None;
        req.parent_chat_id = None;
        req.handoff_from_chat_id = None;
        req.quoted_text = None;
        let has_branch = req
            .branch
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        if has_branch && !req.use_worktree {
            return err_resp(
                StatusCode::BAD_REQUEST,
                "agents must use --worktree to target a branch".into(),
            );
        }
    }
    let pid = req
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let has_explicit_wt = req
        .worktree_path
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let is_side_chat = req
        .parent_chat_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());

    if let Some(ref project_id) = pid {
        if !has_explicit_wt && !is_side_chat {
            let project = match state.db.get_project(project_id) {
                Ok(p) => p,
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            if req.use_worktree {
                let Some(proj) = project else {
                    return err_resp(StatusCode::NOT_FOUND, "Project not found".into());
                };
                let repo_path = PathBuf::from(proj.path.trim());
                if proj.path.trim().is_empty() || !repo_path.is_dir() {
                    return err_resp(
                        StatusCode::BAD_REQUEST,
                        "Cannot create a worktree: selected repo has no valid folder path".into(),
                    );
                }
                let hint = req
                    .worktree_hint
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        req.title
                            .as_deref()
                            .map(str::trim)
                            .filter(|t| !t.is_empty() && *t != "New Chat")
                    });
                match git_diff::create_git_worktree(
                    &repo_path,
                    &state.db.worktrees_dir,
                    &proj.name,
                    req.branch.as_deref(),
                    hint,
                )
                .await
                {
                    Ok(wt) => {
                        req.branch = Some(wt.branch);
                        req.worktree_path = Some(wt.path.to_string_lossy().to_string());
                    }
                    Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
                }
            } else if let Some(proj) = project {
                let repo_path = PathBuf::from(proj.path.trim());
                if !proj.path.trim().is_empty() && repo_path.is_dir() {
                    let requested_branch = req
                        .branch
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    if let Some(target_branch) = requested_branch {
                        match git_diff::checkout_git_branch(&repo_path, &target_branch).await {
                            Ok(checked_out) => {
                                req.branch = Some(checked_out);
                            }
                            Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
                        }
                    } else {
                        req.branch = git_diff::current_git_branch(&repo_path).await;
                    }
                }
            }
        }
    }

    match state.db.create_chat(req) {
        Ok(chat) => {
            state.events.publish(ServerEvent::ChatUpdated(chat.clone()));
            (StatusCode::CREATED, Json(chat)).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_chat(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_chat(&id) {
        Ok(Some(chat)) => Json(chat).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn is_git_worktree_branch_conflict(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("already used by worktree") || lower.contains("already checked out")
}

async fn has_other_active_stream_on_repo(
    state: &AppState,
    current_chat_id: &str,
    project_id: &str,
) -> bool {
    let active_ids: Vec<String> = {
        let map = state.active_streams.lock().await;
        map.keys()
            .filter(|cid| cid.as_str() != current_chat_id)
            .cloned()
            .collect()
    };
    for other_id in active_ids {
        if let Ok(Some(other_chat)) = state.db.get_chat(&other_id) {
            let same_project = other_chat.project_id.as_deref() == Some(project_id);
            let other_in_wt = other_chat
                .worktree_path
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty());
            if same_project && !other_in_wt {
                return true;
            }
        }
    }
    false
}

async fn update_chat(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    Path(id): Path<String>,
    Json(mut req): Json<UpdateChatReq>,
) -> Response {
    let existing_chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if let Err(resp) = enforce_agent_chat_ownership(auth_ext.as_ref(), &existing_chat) {
        return resp;
    }
    if matches!(auth_ext, Some(Extension(AuthContext::AgentSession(_)))) {
        if req.project_id.is_some()
            || req.branch.is_some()
            || req.worktree_path.is_some()
            || req.use_worktree
            || req.leave_worktree
        {
            return err_resp(
                StatusCode::FORBIDDEN,
                "Agent sessions cannot modify chat workspace, project, or branch settings".into(),
            );
        }
    }

    if let Some(ref next_state) = req.inbox_state {
        match normalize_and_validate_inbox_state(next_state.as_deref()) {
            Ok(normalized) => req.inbox_state = Some(normalized),
            Err(msg) => return err_resp(StatusCode::BAD_REQUEST, msg),
        }
    }

    let wants_worktree = req.use_worktree;
    let requested_branch = req
        .branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let has_explicit_wt = req
        .worktree_path
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let wants_leave_worktree =
        req.leave_worktree || matches!(req.worktree_path.as_deref().map(str::trim), Some(""));

    let existing_wt = existing_chat
        .worktree_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let project_changed = match req.project_id.as_deref().map(str::trim) {
        Some("") => existing_chat.project_id.is_some(),
        Some(pid) => existing_chat.project_id.as_deref() != Some(pid),
        None => false,
    };
    let active_wt = if project_changed { None } else { existing_wt };

    let mut workspace_changed = match req.worktree_path.as_deref().map(str::trim) {
        Some("") => existing_wt.is_some(),
        Some(wt) => existing_wt != Some(wt),
        None => false,
    };

    let is_branch_or_worktree_op = wants_worktree
        || (wants_leave_worktree && active_wt.is_some())
        || (requested_branch.is_some() && !has_explicit_wt);

    if is_branch_or_worktree_op && state.active_streams.lock().await.contains_key(&id) {
        return err_resp(
            StatusCode::CONFLICT,
            "Cannot switch branch while a response is streaming".into(),
        );
    }

    if wants_worktree
        || (req.leave_worktree && active_wt.is_some())
        || (requested_branch.is_some() && !has_explicit_wt)
    {
        let effective_project_id = match req.project_id.as_deref().map(str::trim) {
            Some("") => None,
            Some(pid) => Some(pid.to_string()),
            None => existing_chat.project_id.clone(),
        };
        let Some(project_id) = effective_project_id else {
            return err_resp(
                StatusCode::BAD_REQUEST,
                "Cannot switch branch or create worktree: chat has no repo selected".into(),
            );
        };
        let project = match state.db.get_project(&project_id) {
            Ok(Some(p)) => p,
            Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        let repo_path = PathBuf::from(project.path.trim());
        if project.path.trim().is_empty() || !repo_path.is_dir() {
            return err_resp(
                StatusCode::BAD_REQUEST,
                "Cannot switch branch or create worktree: selected repo has no valid folder path"
                    .into(),
            );
        }

        if wants_worktree {
            let base_branch = requested_branch
                .as_deref()
                .or(existing_chat.branch.as_deref());
            let hint = req
                .worktree_hint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    let t = existing_chat.title.trim();
                    if !t.is_empty() && t != "New Chat" {
                        Some(t)
                    } else {
                        None
                    }
                });
            match git_diff::create_git_worktree(
                &repo_path,
                &state.db.worktrees_dir,
                &project.name,
                base_branch,
                hint,
            )
            .await
            {
                Ok(wt) => {
                    req.branch = Some(wt.branch);
                    req.worktree_path = Some(wt.path.to_string_lossy().to_string());
                    workspace_changed = true;
                }
                Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
            }
        } else if let Some(target_branch) = requested_branch {
            if let Some(wt_str) = active_wt.filter(|_| !wants_leave_worktree) {
                let already_on_same_wt =
                    existing_chat.branch.as_deref() == Some(target_branch.as_str());
                if !already_on_same_wt {
                    let wt_path = PathBuf::from(wt_str);
                    if !wt_path.is_dir() {
                        return err_resp(
                            StatusCode::CONFLICT,
                            "Chat is in a worktree whose directory no longer exists; pass leave_worktree: true to switch branches in the primary repository".into(),
                        );
                    }
                    match git_diff::checkout_git_branch(&wt_path, &target_branch).await {
                        Ok(checked_out) => {
                            req.branch = Some(checked_out);
                            // Preserve the worktree path; do not silently eject into primary repo.
                            req.worktree_path = None;
                        }
                        Err(e) => {
                            if is_git_worktree_branch_conflict(&e) {
                                return err_resp(
                                    StatusCode::CONFLICT,
                                    format!(
                                        "Chat is in a worktree and branch '{target_branch}' is already checked out elsewhere; pass leave_worktree: true to leave the worktree ({e})"
                                    ),
                                );
                            }
                            return err_resp(StatusCode::BAD_REQUEST, e);
                        }
                    }
                }
            } else {
                if has_other_active_stream_on_repo(&state, &id, &project_id).await {
                    return err_resp(
                        StatusCode::CONFLICT,
                        "Cannot switch branch while a response is streaming in another chat on this repository".into(),
                    );
                }
                match git_diff::checkout_git_branch(&repo_path, &target_branch).await {
                    Ok(checked_out) => {
                        req.branch = Some(checked_out);
                        req.worktree_path = Some(String::new());
                        // Switching branches in-place in the same repo keeps the same cwd
                        // and chat context; only mark workspace_changed if leaving a worktree.
                        if existing_wt.is_some() {
                            workspace_changed = true;
                        }
                    }
                    Err(e) => {
                        let status = if is_git_worktree_branch_conflict(&e) {
                            StatusCode::CONFLICT
                        } else {
                            StatusCode::BAD_REQUEST
                        };
                        return err_resp(status, e);
                    }
                }
            }
        } else if req.leave_worktree && active_wt.is_some() {
            req.worktree_path = Some(String::new());
            req.branch = git_diff::current_git_branch(&repo_path).await;
            workspace_changed = true;
        }
    }

    let agent_changed = match req.agent_id.as_deref().map(str::trim) {
        Some(aid) if !aid.is_empty() => existing_chat.agent_id != aid,
        _ => false,
    };
    let manual_title_edit = req
        .title
        .as_deref()
        .map(str::trim)
        .is_some_and(|t| !t.is_empty() && t != existing_chat.title);
    if manual_title_edit && req.title_locked.is_none() {
        req.title_locked = Some(true);
    }
    let should_evict = project_changed || agent_changed || workspace_changed;
    match state.db.update_chat(&id, req) {
        Ok(Some(chat)) => {
            if should_evict {
                let _ = state.acp_manager.evict_chat_sessions(&id).await;
                let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
            }
            state.events.publish(ServerEvent::ChatUpdated(chat.clone()));
            Json(chat).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_chat(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Some(entry) = state.active_streams.lock().await.remove(&id) {
        if let Some(cancel) = entry.cancel_tx {
            let _ = cancel.send(());
        }
    }
    let _ = state.acp_manager.evict_chat_sessions(&id).await;
    let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
    let _ = state.swarms.stop_for_chat(&id);
    match state.db.delete_chat(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_chat_diff(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    let diff = git_diff::capture_git_diff(&workspace).await;
    Json(diff).into_response()
}

// ============================================================================
// Chat Markdown Files & Inline Document Comments
// ============================================================================

async fn list_chat_markdown_files(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    match markdown_files::list_chat_markdown_files(&state.db, &chat.id, &workspace).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize, Default)]
struct ReadMarkdownFileQuery {
    #[serde(default)]
    path: String,
}

async fn read_chat_markdown_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ReadMarkdownFileQuery>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    match markdown_files::read_chat_markdown_file(&state.db, &chat.id, &workspace, &q.path).await {
        Ok(doc) => Json(doc).into_response(),
        Err(ReadMarkdownError::BadRequest(msg)) => err_resp(StatusCode::BAD_REQUEST, msg),
        Err(ReadMarkdownError::Forbidden(msg)) => err_resp(StatusCode::FORBIDDEN, msg),
        Err(ReadMarkdownError::NotFound(msg)) => err_resp(StatusCode::NOT_FOUND, msg),
        Err(ReadMarkdownError::PayloadTooLarge(msg)) => {
            err_resp(StatusCode::PAYLOAD_TOO_LARGE, msg)
        }
        Err(ReadMarkdownError::Internal(msg)) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg),
    }
}

#[derive(Debug, Deserialize, Default)]
struct ReadChatFileQuery {
    #[serde(default)]
    path: String,
    #[serde(default)]
    download: Option<String>,
    #[serde(default)]
    preview: Option<String>,
    #[serde(default)]
    from: Option<String>,
}

fn map_read_file_err(err: ReadMarkdownError) -> Response {
    match err {
        ReadMarkdownError::BadRequest(msg) => err_resp(StatusCode::BAD_REQUEST, msg),
        ReadMarkdownError::Forbidden(msg) => err_resp(StatusCode::FORBIDDEN, msg),
        ReadMarkdownError::NotFound(msg) => err_resp(StatusCode::NOT_FOUND, msg),
        ReadMarkdownError::PayloadTooLarge(msg) => err_resp(StatusCode::PAYLOAD_TOO_LARGE, msg),
        ReadMarkdownError::Internal(msg) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg),
    }
}

async fn read_chat_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ReadChatFileQuery>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    match markdown_files::read_chat_file(&state.db, &chat.id, &workspace, &q.path).await {
        Ok(file) => Json(file).into_response(),
        Err(e) => map_read_file_err(e),
    }
}

fn parse_single_byte_range(range_header: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = range_header.trim().strip_prefix("bytes=")?;
    // Only handle a single byte range; multi-range falls back to full content.
    if spec.contains(',') {
        return None;
    }
    let (start_s, end_s) = spec.split_once('-')?;
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        // Suffix range: bytes=-N
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }
    let start: u64 = start_s.parse().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.is_empty() {
        total_len - 1
    } else {
        let parsed_end: u64 = end_s.parse().ok()?;
        parsed_end.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn safe_disposition_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|&c| !c.is_control() && c != '"' && c != '\\' && c != '/' && c != '\n' && c != '\r')
        .collect();
    if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned
    }
}

async fn serve_chat_file_raw(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<ReadChatFileQuery>,
) -> Response {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);

    let (resolved, mut file, meta, kind, mime) =
        match markdown_files::open_chat_file_raw(
            &state.db,
            &chat.id,
            &workspace,
            &q.path,
            q.from.as_deref(),
        )
        .await
        {
            Ok(v) => v,
            Err(e) => return map_read_file_err(e),
        };

    let total_len = meta.len();
    let explicit_download = matches!(q.download.as_deref(), Some("1" | "true" | "yes"));
    let html_preview = kind == "html"
        && !explicit_download
        && matches!(q.preview.as_deref(), Some("1" | "true" | "yes"));
    let force_download = explicit_download
        || (kind == "html" && !html_preview)
        || kind == "binary";

    let range_header = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let (status, start, content_len, content_range_hdr) = if let Some(rh) = range_header.as_deref() {
        if let Some((start, end)) = parse_single_byte_range(rh, total_len) {
            let len = end - start + 1;
            if let Err(e) = file.seek(std::io::SeekFrom::Start(start)).await {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Seek failed: {e}"));
            }
            (
                StatusCode::PARTIAL_CONTENT,
                start,
                len,
                Some(format!("bytes {start}-{end}/{total_len}")),
            )
        } else if total_len > 0 && rh.trim().starts_with("bytes=") && !rh.contains(',') {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            if let Ok(v) = format!("bytes */{total_len}").parse() {
                resp.headers_mut().insert(header::CONTENT_RANGE, v);
            }
            return resp;
        } else {
            (StatusCode::OK, 0, total_len, None)
        }
    } else {
        (StatusCode::OK, 0, total_len, None)
    };
    let _ = start;

    let limited = file.take(content_len);
    let stream = futures_util::stream::try_unfold(limited, |mut reader| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match reader.read(&mut buf).await {
            Ok(0) => Ok::<_, std::io::Error>(None),
            Ok(n) => {
                buf.truncate(n);
                Ok(Some((Bytes::from(buf), reader)))
            }
            Err(e) => Err(e),
        }
    });

    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    let hdrs = resp.headers_mut();
    if let Ok(v) = mime.parse() {
        hdrs.insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = content_len.to_string().parse() {
        hdrs.insert(header::CONTENT_LENGTH, v);
    }
    hdrs.insert(header::ACCEPT_RANGES, header::HeaderValue::from_static("bytes"));
    hdrs.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    hdrs.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );

    // Chromium's built-in PDF viewer inside an iframe breaks under `sandbox`, so PDF gets a
    // PDFium-compatible CSP. Interactive HTML previews (`?preview=1`) run on the backend origin
    // (cross-origin from the Electron/Vite app UI) without CSP `sandbox` so mockups using
    // `localStorage`, `sessionStorage`, or URL params work fully in iframes and webviews.
    let csp = if html_preview {
        "default-src 'self' data: blob: http: https:; script-src 'unsafe-inline' 'unsafe-eval' data: blob: http: https:; style-src 'unsafe-inline' data: blob: http: https:; img-src 'self' data: blob: http: https:; font-src 'self' data: blob: http: https:; connect-src 'self' http: https: data: blob:"
    } else {
        match kind {
            "pdf" => "default-src 'self'; object-src 'self'; style-src 'unsafe-inline'",
            "image" | "video" | "audio" | "font" => {
                "default-src 'none'; media-src 'self'; img-src 'self'; style-src 'unsafe-inline'"
            }
            _ => "default-src 'none'; sandbox",
        }
    };
    if let Ok(v) = csp.parse() {
        hdrs.insert(header::CONTENT_SECURITY_POLICY, v);
    }

    if let Some(cr) = content_range_hdr {
        if let Ok(v) = cr.parse() {
            hdrs.insert(header::CONTENT_RANGE, v);
        }
    }

    let safe_name = safe_disposition_filename(&resolved.name);
    let disp = if force_download {
        format!("attachment; filename=\"{safe_name}\"")
    } else {
        format!("inline; filename=\"{safe_name}\"")
    };
    if let Ok(v) = disp.parse() {
        hdrs.insert(header::CONTENT_DISPOSITION, v);
    }

    resp
}

#[derive(Debug, Deserialize, Default)]
struct ListDocCommentsQuery {
    #[serde(default)]
    file_path: Option<String>,
}

async fn list_doc_comments(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ListDocCommentsQuery>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    let normalized_filter = q
        .file_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|fp| {
            let norm = markdown_files::normalize_doc_path_key(&workspace, fp);
            if norm.is_empty() {
                fp.to_string()
            } else {
                norm
            }
        });
    match state
        .db
        .list_doc_comments(&chat.id, normalized_filter.as_deref())
    {
        Ok(comments) => Json(json!({ "comments": comments })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_doc_comment(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(mut req): Json<CreateDocCommentReq>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if req.file_path.trim().is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "file_path is required".into());
    }
    if req.body.trim().is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "body is required".into());
    }
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    let validated_path =
        match markdown_files::validate_comment_file_path(&state.db, &chat.id, &workspace, &req.file_path) {
            Ok(p) => p,
            Err(ReadMarkdownError::BadRequest(msg)) => {
                return err_resp(StatusCode::BAD_REQUEST, msg);
            }
            Err(ReadMarkdownError::Forbidden(msg)) => return err_resp(StatusCode::FORBIDDEN, msg),
            Err(ReadMarkdownError::NotFound(msg)) => return err_resp(StatusCode::NOT_FOUND, msg),
            Err(ReadMarkdownError::PayloadTooLarge(msg)) => {
                return err_resp(StatusCode::PAYLOAD_TOO_LARGE, msg);
            }
            Err(ReadMarkdownError::Internal(msg)) => {
                return err_resp(StatusCode::INTERNAL_SERVER_ERROR, msg);
            }
        };
    if let Err(msg) = Database::validate_doc_comment_ranges(req.block_index, req.line_start, req.line_end) {
        return err_resp(StatusCode::BAD_REQUEST, msg);
    }
    req.file_path = validated_path;
    match state.db.create_doc_comment(&chat.id, req) {
        Ok(comment) => (StatusCode::CREATED, Json(comment)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_doc_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
    Json(req): Json<UpdateDocCommentReq>,
) -> Response {
    if let Some(ref body) = req.body {
        if body.trim().is_empty() {
            return err_resp(StatusCode::BAD_REQUEST, "body cannot be empty".into());
        }
    }
    if let Some(ref status) = req.status {
        let trimmed = status.trim();
        if !Database::is_valid_doc_comment_status(trimmed) {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!("Invalid status '{trimmed}': expected open, sent, or resolved"),
            );
        }
    }
    match state.db.update_doc_comment(&comment_id, req) {
        Ok(Some(comment)) => Json(comment).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Document comment not found".into()),
        Err(e)
            if e.contains("cannot be negative")
                || e.contains("cannot be less than")
                || e.contains("cannot be empty")
                || e.contains("Invalid status") =>
        {
            err_resp(StatusCode::BAD_REQUEST, e)
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_doc_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
) -> Response {
    match state.db.delete_doc_comment(&comment_id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Document comment not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn mark_doc_comments_sent(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MarkDocCommentsSentReq>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match state.db.mark_doc_comments_sent(
        &chat.id,
        &req.comment_ids,
        req.sent_message_id.as_deref(),
    ) {
        Ok(comments) => Json(json!({ "comments": comments })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize, Default)]
struct ChangeGuideQuery {
    #[serde(default)]
    scope: Option<String>,
}

async fn get_chat_guide(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ChangeGuideQuery>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    let requested_scope = git_diff::normalize_guide_scope(q.scope.as_deref());
    let scoped = git_diff::capture_scoped_git_diff(&workspace, requested_scope).await;

    let reviewed_files = if scoped.available && !scoped.diff_fingerprint.is_empty() {
        state
            .db
            .get_change_guide_reviewed(&chat.id, &scoped.diff_fingerprint)
            .unwrap_or_default()
    } else {
        vec![]
    };

    if scoped.available && !scoped.diff_fingerprint.is_empty() {
        if let Ok(Some(mut cached)) =
            state
                .db
                .get_cached_change_guide(&chat.id, &scoped.scope, &scoped.diff_fingerprint)
        {
            cached.requested_scope = scoped.requested_scope;
            cached.reviewed_files = reviewed_files;
            cached.raw_diff = scoped.raw_diff;
            cached.truncated = scoped.truncated;
            return Json(cached).into_response();
        }
    }

    let guide = change_guide::build_deterministic_guide(&scoped, reviewed_files);
    Json(guide).into_response()
}

async fn generate_chat_guide(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ChangeGuideQuery>,
    body: Bytes,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let req: GenerateChangeGuideReq = if body.is_empty() {
        GenerateChangeGuideReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(parsed) => parsed,
            Err(e) => return err_resp(StatusCode::BAD_REQUEST, format!("Invalid JSON body: {e}")),
        }
    };
    let requested_scope =
        git_diff::normalize_guide_scope(req.scope.as_deref().or(q.scope.as_deref()));

    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    let scoped = git_diff::capture_scoped_git_diff(&workspace, requested_scope).await;
    let reviewed_files = if scoped.available && !scoped.diff_fingerprint.is_empty() {
        state
            .db
            .get_change_guide_reviewed(&chat.id, &scoped.diff_fingerprint)
            .unwrap_or_default()
    } else {
        vec![]
    };
    let recent_messages = state.db.list_messages(&chat.id).unwrap_or_default();

    let guide = change_guide::generate_change_guide(
        &scoped,
        reviewed_files,
        &chat.agent_id,
        &chat.title,
        &recent_messages,
        &settings,
        &workspace,
    )
    .await;

    // Only cache AI-synthesized guides so a transient generation failure never overwrites a cached AI guide.
    if guide.available && guide.source == "ai" && !guide.diff_fingerprint.is_empty() {
        let _ = state.db.upsert_cached_change_guide(
            &chat.id,
            &guide.scope,
            &guide.diff_fingerprint,
            &guide,
        );
    }

    Json(guide).into_response()
}

async fn update_chat_guide_reviewed(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateChangeGuideReviewedReq>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let fp = req.diff_fingerprint.trim();
    if fp.is_empty() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "diff_fingerprint cannot be empty".into(),
        );
    }
    match state
        .db
        .upsert_change_guide_reviewed(&chat.id, fp, &req.reviewed_files)
    {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn build_handoff_summary(chat: &Chat, messages: &[ChatMessage]) -> String {
    let mut lines = vec![
        format!("Source thread: \"{}\" (agent: {}, model: {})", chat.title, chat.agent_id, chat.model),
        format!("Messages exchanged: {}", messages.len()),
    ];
    if messages.is_empty() {
        lines.push("No prior messages yet.".to_string());
        return lines.join("\n");
    }

    lines.push("\nKey recent turns:".to_string());
    let start = messages.len().saturating_sub(8);
    for msg in &messages[start..] {
        let role = if msg.role == "user" { "User" } else { "Assistant" };
        let clean: String = msg.content.split_whitespace().collect::<Vec<_>>().join(" ");
        let truncated: String = if clean.chars().count() > 280 {
            let mut s: String = clean.chars().take(279).collect();
            s.push('…');
            s
        } else {
            clean
        };
        if !truncated.is_empty() {
            lines.push(format!("- **{role}**: {truncated}"));
        }
        if !msg.tool_calls.is_empty() {
            let tc_names: Vec<&str> = msg.tool_calls.iter().map(|t| t.title.as_str()).collect();
            lines.push(format!("  (Tools used: {})", tc_names.join(", ")));
        }
    }
    lines.join("\n")
}

async fn preview_handoff(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let messages = state.db.list_messages(&id).unwrap_or_default();
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &chat, &settings);
    let git_diff = git_diff::capture_git_diff(&workspace).await;
    let summary = build_handoff_summary(&chat, &messages);

    Json(HandoffPreviewResponse {
        source_chat_id: chat.id,
        summary,
        git_diff,
    })
    .into_response()
}

async fn execute_handoff(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<HandoffReq>,
) -> Response {
    let source_chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let target_agent_id = req.target_agent_id.trim();
    if target_agent_id.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "target_agent_id is required".into());
    }
    let target_agent = state.agents.get(target_agent_id);
    let target_model = req
        .target_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            target_agent
                .as_ref()
                .map(|a| a.default_model.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| source_chat.model.clone());

    let messages = state.db.list_messages(&id).unwrap_or_default();
    let settings = state.db.get_settings().unwrap_or_default();
    let workspace = resolve_chat_workspace(&state, &source_chat, &settings);

    let summary = req
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| build_handoff_summary(&source_chat, &messages));

    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Handoff: {}", source_chat.title));

    let new_chat = match state.db.create_chat(CreateChatReq {
        title: Some(title),
        model: Some(target_model),
        agent_id: Some(target_agent_id.to_string()),
        project_id: source_chat.project_id.clone(),
        branch: source_chat.branch.clone(),
        worktree_path: source_chat.worktree_path.clone(),
        use_worktree: false,
        worktree_hint: None,
        handoff_from_chat_id: Some(source_chat.id.clone()),
        parent_chat_id: None,
        quoted_text: None,
        created_by: None,
        ..Default::default()
    }) {
        Ok(c) => c,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let mut prompt_sections = vec![
        format!(
            "You are taking over a thread handed off from `{}` (chat `{}`).",
            source_chat.agent_id, source_chat.id
        ),
        format!("## Handoff Summary\n{summary}"),
    ];

    if req.include_git_diff {
        let diff = git_diff::capture_git_diff(&workspace).await;
        if diff.available && !diff.files.is_empty() {
            let mut diff_section = format!(
                "## Current Git Working Tree ({})\n{}\n",
                diff.branch.as_deref().unwrap_or("detached"),
                diff.summary
            );
            for f in &diff.files {
                diff_section.push_str(&format!(
                    "- [{}] {} (+{}/-{})\n",
                    f.status, f.path, f.additions, f.deletions
                ));
            }
            if !diff.raw_diff.trim().is_empty() {
                let trimmed: String = diff.raw_diff.chars().take(12_000).collect();
                diff_section.push_str(&format!("\n```diff\n{trimmed}\n```"));
            }
            prompt_sections.push(diff_section);
        }
    }

    if let Some(instr) = req.instructions.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        prompt_sections.push(format!("## Next Instructions\n{instr}"));
    } else {
        prompt_sections.push(
            "## Next Instructions\nReview the handoff context above and continue the task.".to_string(),
        );
    }

    let initial_prompt = prompt_sections.join("\n\n");

    (
        StatusCode::CREATED,
        Json(HandoffResponse {
            chat: new_chat,
            initial_prompt,
        }),
    )
        .into_response()
}

// ============================================================================
// Messages & Streaming
// ============================================================================

async fn list_messages(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_chat(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_messages(&id) {
        Ok(msgs) => Json(msgs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn clear_chat_messages(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Some(entry) = state.active_streams.lock().await.remove(&id) {
        if let Some(cancel) = entry.cancel_tx {
            let _ = cancel.send(());
        }
    }
    let _ = state.acp_manager.evict_chat_sessions(&id).await;
    let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
    match state.db.clear_chat_messages(&id) {
        Ok(()) => {
            if let Ok(Some(updated)) = state.db.get_chat(&id) {
                state.events.publish(ServerEvent::ChatUpdated(updated));
            }
            Json(json!({ "cleared": true })).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchMessageReq>,
) -> Response {
    match state.db.update_message(&id, &req.content) {
        Ok(Some(msg)) => Json(msg).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_message(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_message(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_active_streams(State(state): State<AppState>) -> Response {
    let map = state.active_streams.lock().await;
    let snapshots: Vec<ActiveStreamSnapshot> = map
        .values()
        .map(|entry| entry.snapshot.clone())
        .collect();
    Json(snapshots).into_response()
}

fn enforce_agent_chat_ownership(
    auth_ext: Option<&Extension<AuthContext>>,
    chat: &Chat,
) -> Result<(), Response> {
    if let Some(Extension(AuthContext::AgentSession(info))) = auth_ext {
        if chat.created_by.as_deref() != Some(info.chat_id.as_str()) {
            return Err(err_resp(
                StatusCode::FORBIDDEN,
                "Agent sessions may only drive chats they created".into(),
            ));
        }
    }
    Ok(())
}

async fn stop_chat_stream(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    Path(id): Path<String>,
) -> Response {
    if matches!(auth_ext, Some(Extension(AuthContext::AgentSession(_)))) {
        let chat = match state.db.get_chat(&id) {
            Ok(Some(c)) => c,
            Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        if let Err(resp) = enforce_agent_chat_ownership(auth_ext.as_ref(), &chat) {
            return resp;
        }
    }
    let stopped = if let Some(entry) = state.active_streams.lock().await.remove(&id) {
        if let Some(cancel) = entry.cancel_tx {
            let _ = cancel.send(());
        }
        true
    } else {
        false
    };
    Json(json!({ "stopped": stopped })).into_response()
}

const DEV_RELOAD_HANDOFF_FILE: &str = "dev-reload-resume.json";
const DEV_RELOAD_RESUME_PROMPT: &str = "The local backend just reloaded to apply a dev update while your previous turn was running. Please continue from where you left off.";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DevReloadSwarmWorker {
    swarm_id: String,
    member: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DevReloadHandoff {
    chat_ids: Vec<String>,
    #[serde(default)]
    swarm_workers: Vec<DevReloadSwarmWorker>,
    created_at_unix: i64,
}

fn dev_reload_handoff_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join(DEV_RELOAD_HANDOFF_FILE)
}

async fn prepare_dev_reload(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
) -> Response {
    if matches!(auth_ext, Some(Extension(AuthContext::AgentSession(_)))) {
        return err_resp(
            StatusCode::FORBIDDEN,
            "Agent sessions cannot trigger dev backend reload".into(),
        );
    }

    // 1. Collect & gracefully cancel all actively streaming chats so their partial
    //    messages and persisted session_ids are flushed cleanly before restart.
    let chat_ids: Vec<String> = {
        let mut map = state.active_streams.lock().await;
        let mut ids = Vec::with_capacity(map.len());
        for (chat_id, entry) in map.iter_mut() {
            ids.push(chat_id.clone());
            if let Some(cancel) = entry.cancel_tx.take() {
                let _ = cancel.send(());
            }
        }
        ids
    };

    if !chat_ids.is_empty() {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if state.active_streams.lock().await.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    // 2. Snapshot any currently working swarm members and stop them cleanly.
    let swarm_workers: Vec<DevReloadSwarmWorker> = state
        .swarms
        .active_working_members()
        .into_iter()
        .map(|(swarm_id, member)| DevReloadSwarmWorker { swarm_id, member })
        .collect();
    if !swarm_workers.is_empty() {
        state.swarms.shutdown_all();
    }

    // 3. Persist the handoff file so the restarted backend resumes interrupted work.
    let handoff_path = dev_reload_handoff_path(&state.data_dir);
    if chat_ids.is_empty() && swarm_workers.is_empty() {
        let _ = std::fs::remove_file(&handoff_path);
    } else {
        let handoff = DevReloadHandoff {
            chat_ids: chat_ids.clone(),
            swarm_workers: swarm_workers.clone(),
            created_at_unix: Utc::now().timestamp(),
        };
        if let Ok(json_bytes) = serde_json::to_vec_pretty(&handoff) {
            if let Err(e) = std::fs::write(&handoff_path, json_bytes) {
                eprintln!("[dev-reload] failed to write handoff file: {e}");
                return err_resp(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Failed to write reload handoff file: {e}"),
                );
            }
        }
    }

    Json(json!({
        "paused_chats": chat_ids,
        "paused_swarm_workers": swarm_workers,
    }))
    .into_response()
}

pub async fn resume_after_dev_reload(state: AppState) {
    let handoff_path = dev_reload_handoff_path(&state.data_dir);
    let raw = match std::fs::read_to_string(&handoff_path) {
        Ok(s) => s,
        Err(_) => return,
    };
    // Remove immediately so a startup crash can never cause a resume loop.
    let _ = std::fs::remove_file(&handoff_path);

    let handoff: DevReloadHandoff = match serde_json::from_str(&raw) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("[dev-reload] ignoring unreadable handoff file: {e}");
            return;
        }
    };

    // Ignore stale handoffs older than 5 minutes.
    if Utc::now().timestamp() - handoff.created_at_unix > 300 {
        return;
    }

    if handoff.chat_ids.is_empty() && handoff.swarm_workers.is_empty() {
        return;
    }

    // Give the UI WebSocket a short window to reconnect so resumed streams appear live.
    tokio::time::sleep(Duration::from_millis(450)).await;

    for chat_id in handoff.chat_ids {
        let chat = match state.db.get_chat(&chat_id) {
            Ok(Some(c)) => c,
            _ => continue,
        };
        let (stream_id, cancel_rx, initial_snapshot) =
            match try_register_active_stream(&state, &chat).await {
                Ok(v) => v,
                Err(_) => continue,
            };
        let req = SendChatMessageReq {
            content: DEV_RELOAD_RESUME_PROMPT.to_string(),
            model: None,
            agent_id: None,
            attachments: Vec::new(),
            context_items: Vec::new(),
        };
        let prepared = match prepare_chat_send(&state, chat, req) {
            Ok(p) => p,
            Err(_) => {
                let mut map = state.active_streams.lock().await;
                if map.get(&chat_id).is_some_and(|e| e.stream_id == stream_id) {
                    map.remove(&chat_id);
                }
                continue;
            }
        };
        spawn_chat_stream_task(
            state.clone(),
            prepared.chat,
            Some(prepared.user_message),
            prepared.updated_chat,
            prepared.effective_model,
            prepared.effective_agent_id,
            prepared.context_items,
            stream_id,
            cancel_rx,
            initial_snapshot,
            None,
        );
    }

    for worker in handoff.swarm_workers {
        let _ = state
            .swarms
            .resume_worker_after_reload(&worker.swarm_id, &worker.member);
    }
}

async fn reset_chat_context(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_chat(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    let acp_evicted = state.acp_manager.evict_chat_sessions(&id).await;
    let legacy_evicted =
        integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
    let _ = state.db.set_chat_context_usage(&id, None);
    if let Ok(Some(updated)) = state.db.get_chat(&id) {
        state.events.publish(ServerEvent::ChatUpdated(updated));
    }
    Json(json!({ "reset": true, "evicted": acp_evicted + legacy_evicted })).into_response()
}

fn upsert_tool_call(list: &mut Vec<ToolCallRecord>, incoming: ToolCallRecord) {
    if let Some(existing) = list.iter_mut().find(|tc| tc.id == incoming.id) {
        if !incoming.title.is_empty() && incoming.title != "Tool call" {
            existing.title = incoming.title;
        }
        if !incoming.kind.is_empty() {
            existing.kind = incoming.kind;
        }
        if !incoming.status.is_empty() {
            existing.status = incoming.status;
        }
        if incoming.input.is_some() {
            existing.input = incoming.input;
        }
        if incoming.output.is_some() {
            existing.output = incoming.output;
        }
        if incoming.diff.is_some() {
            existing.diff = incoming.diff;
        }
    } else {
        list.push(incoming);
    }
}

async fn emit_sse(
    sse_tx: &Option<mpsc::Sender<Result<Event, Infallible>>>,
    event_name: &str,
    data: String,
) {
    if let Some(tx) = sse_tx {
        let _ = tx
            .send(Ok(Event::default().event(event_name).data(data)))
            .await;
    }
}

struct PreparedChatSend {
    chat: Chat,
    user_message: ChatMessage,
    updated_chat: Option<Chat>,
    effective_model: String,
    effective_agent_id: String,
    context_items: Vec<AttachedContextItem>,
}

fn prepare_chat_send(
    state: &AppState,
    mut chat: Chat,
    req: SendChatMessageReq,
) -> Result<PreparedChatSend, Response> {
    let requested_model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let effective_model = requested_model
        .clone()
        .unwrap_or_else(|| chat.model.clone());

    let requested_agent = req
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let effective_agent_id = requested_agent
        .clone()
        .unwrap_or_else(|| chat.agent_id.clone());

    let needs_title = chat.title.trim().is_empty() || chat.title == "New Chat";
    let needs_model_update = requested_model.as_deref().is_some_and(|m| m != chat.model);
    let needs_agent_update = requested_agent
        .as_deref()
        .is_some_and(|a| a != chat.agent_id);
    let mut updated_chat: Option<Chat> = None;

    if needs_title || needs_model_update || needs_agent_update {
        let new_title = if needs_title {
            Some(derive_chat_title(&req.content, &req.attachments))
        } else {
            None
        };
        if let Ok(Some(c)) = state.db.update_chat(
            &chat.id,
            UpdateChatReq {
                title: new_title,
                model: if needs_model_update {
                    Some(effective_model.clone())
                } else {
                    None
                },
                agent_id: if needs_agent_update {
                    Some(effective_agent_id.clone())
                } else {
                    None
                },
                project_id: None,
                pinned: None,
                ..Default::default()
            },
        ) {
            chat = c.clone();
            updated_chat = Some(c);
        }
    }

    let context_items = req.context_items.clone();
    let user_message = state
        .db
        .create_message_full(
            &chat.id,
            "user",
            &req.content,
            None,
            req.attachments,
            vec![],
            vec![],
            vec![],
            context_items.clone(),
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    Ok(PreparedChatSend {
        chat,
        user_message,
        updated_chat,
        effective_model,
        effective_agent_id,
        context_items,
    })
}

fn build_active_stream_entry(
    chat: &Chat,
) -> (String, oneshot::Receiver<()>, ActiveStreamEntry) {
    let stream_id = Uuid::new_v4().to_string();
    let started_at_ms = Utc::now().timestamp_millis();
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
    let snapshot = ActiveStreamSnapshot {
        chat_id: chat.id.clone(),
        content: String::new(),
        thoughts: Vec::new(),
        tool_calls: Vec::new(),
        plan: Vec::new(),
        context_usage: chat.context_usage.clone(),
        started_at_ms,
    };
    let entry = ActiveStreamEntry {
        stream_id: stream_id.clone(),
        cancel_tx: Some(cancel_tx),
        snapshot,
    };
    (stream_id, cancel_rx, entry)
}

async fn insert_active_stream(
    state: &AppState,
    chat: &Chat,
) -> (String, oneshot::Receiver<()>, ActiveStreamSnapshot) {
    let (stream_id, cancel_rx, entry) = build_active_stream_entry(chat);
    let snapshot = entry.snapshot.clone();
    let mut map = state.active_streams.lock().await;
    if let Some(prev) = map.insert(chat.id.clone(), entry) {
        if let Some(prev_cancel) = prev.cancel_tx {
            let _ = prev_cancel.send(());
        }
    }
    (stream_id, cancel_rx, snapshot)
}

async fn try_register_active_stream(
    state: &AppState,
    chat: &Chat,
) -> Result<(String, oneshot::Receiver<()>, ActiveStreamSnapshot), Response> {
    let (stream_id, cancel_rx, entry) = build_active_stream_entry(chat);
    let snapshot = entry.snapshot.clone();
    let mut map = state.active_streams.lock().await;
    if map.contains_key(&chat.id) {
        return Err(err_resp(
            StatusCode::CONFLICT,
            "Chat is already streaming".into(),
        ));
    }
    map.insert(chat.id.clone(), entry);
    Ok((stream_id, cancel_rx, snapshot))
}

#[allow(clippy::too_many_arguments)]
fn spawn_chat_stream_task(
    state: AppState,
    chat: Chat,
    initial_user_msg: Option<ChatMessage>,
    updated_chat: Option<Chat>,
    effective_model: String,
    effective_agent_id: String,
    attached_context_items: Vec<AttachedContextItem>,
    stream_id: String,
    cancel_rx: oneshot::Receiver<()>,
    initial_snapshot: ActiveStreamSnapshot,
    sse_tx: Option<mpsc::Sender<Result<Event, Infallible>>>,
) {
    tokio::spawn(async move {
        if let Some(ref umsg) = initial_user_msg {
            state
                .events
                .publish(ServerEvent::ChatUserMessage(umsg.clone()));
            if let Ok(data) = serde_json::to_string(umsg) {
                emit_sse(&sse_tx, "user_message", data).await;
            }
            if chat.parent_chat_id.is_none() && !chat.archived {
                state.chat_title.schedule(state.clone(), chat.id.clone());
            }
        }
        if let Some(ref c) = updated_chat {
            state.events.publish(ServerEvent::ChatUpdated(c.clone()));
            if let Ok(data) = serde_json::to_string(c) {
                emit_sse(&sse_tx, "chat_updated", data).await;
            }
        }

        {
            let map = state.active_streams.lock().await;
            if map.get(&chat.id).is_some_and(|e| e.stream_id == stream_id) {
                state
                    .events
                    .publish(ServerEvent::ChatStreamSnapshot(initial_snapshot));
            }
        }

        let history = match state.db.list_messages(&chat.id) {
            Ok(h) => h,
            Err(e) => {
                {
                    let mut map = state.active_streams.lock().await;
                    let superseded = match map.get(&chat.id) {
                        Some(entry) if entry.stream_id == stream_id => {
                            map.remove(&chat.id);
                            false
                        }
                        Some(_) => true,
                        None => false,
                    };
                    if !superseded {
                        state.events.publish(ServerEvent::ChatError {
                            chat_id: chat.id.clone(),
                            error: e.clone(),
                        });
                    }
                }
                emit_sse(&sse_tx, "error", json!({ "error": e }).to_string()).await;
                return;
            }
        };

        let settings = state.db.get_settings().unwrap_or_default();
        let project = chat
            .project_id
            .as_deref()
            .and_then(|pid| state.db.get_project(pid).ok().flatten());
        let workspace = resolve_chat_workspace(&state, &chat, &settings);

        // Pre-fetch attached context items into a clean prompt block, and inject the
        // built-in `/clank` swarm skill whenever the user invokes `/clank` in any chat.
        let mut context_parts: Vec<String> = Vec::new();
        let latest_user_invokes_clank = history
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| crate::skills::invokes_clank_skill(&m.content))
            .unwrap_or(false);
        if latest_user_invokes_clank {
            context_parts.push(crate::skills::build_clank_injection_block(&chat.id));
        }
        if !attached_context_items.is_empty() {
            let fetched = state
                .external
                .fetch_context_prompt_block(&attached_context_items, Some(&workspace), &settings)
                .await;
            if !fetched.trim().is_empty() {
                context_parts.push(fetched);
            }
        }
        let context_block = context_parts.join("\n\n");

        let (acp_tx, mut acp_rx) = mpsc::channel::<AcpStreamEvent>(128);
        let workspace_override = chat
            .worktree_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let turn_req = AcpTurnRequest {
            chat_id: chat.id.clone(),
            agent_id: effective_agent_id,
            model: Some(effective_model.clone()),
            project,
            workspace_override,
            branch: chat.branch.clone(),
            history,
            context_block,
            settings,
            attachments_dir: state.db.attachments_dir.clone(),
        };

        let acp_mgr = state.acp_manager.clone();
        let turn_handle =
            tokio::spawn(async move { acp_mgr.stream_turn(turn_req, acp_tx, cancel_rx).await });

        let mut accumulated = String::new();
        let mut thoughts: Vec<String> = Vec::new();
        let mut tool_calls: Vec<ToolCallRecord> = Vec::new();
        let mut plan: Vec<PlanEntry> = Vec::new();
        let mut stream_err: Option<String> = None;
        let mut clank_router = ClankNarrationRouter::default();

        while let Some(ev) = acp_rx.recv().await {
            match ev {
                AcpStreamEvent::Delta(text) => {
                    let live_clank = state.swarms.live_for_chat(&chat.id);
                    if let Some(chat_text) = clank_router.on_delta(
                        &text,
                        live_clank.as_deref(),
                        Instant::now(),
                        &accumulated,
                    ) {
                        forward_chat_delta(
                            &state,
                            &chat.id,
                            &stream_id,
                            &sse_tx,
                            &mut accumulated,
                            chat_text,
                        )
                        .await;
                    }
                }
                AcpStreamEvent::Thought(text) => {
                    thoughts.push(text.clone());
                    {
                        let mut map = state.active_streams.lock().await;
                        if let Some(entry) = map.get_mut(&chat.id) {
                            if entry.stream_id == stream_id {
                                entry.snapshot.thoughts.push(text.clone());
                                state.events.publish(ServerEvent::ChatThought {
                                    chat_id: chat.id.clone(),
                                    text: text.clone(),
                                });
                            }
                        }
                    }
                    let payload = json!({ "text": text }).to_string();
                    emit_sse(&sse_tx, "thought", payload).await;
                }
                AcpStreamEvent::ToolCall(tc) => {
                    let live_clank = state.swarms.live_for_chat(&chat.id);
                    clank_router.on_tool_call(live_clank.as_deref());
                    upsert_tool_call(&mut tool_calls, tc.clone());
                    {
                        let mut map = state.active_streams.lock().await;
                        if let Some(entry) = map.get_mut(&chat.id) {
                            if entry.stream_id == stream_id {
                                upsert_tool_call(&mut entry.snapshot.tool_calls, tc.clone());
                                state.events.publish(ServerEvent::ChatToolCall {
                                    chat_id: chat.id.clone(),
                                    tool_call: tc.clone(),
                                });
                            }
                        }
                    }
                    if let Ok(payload) = serde_json::to_string(&tc) {
                        emit_sse(&sse_tx, "tool_call", payload).await;
                    }
                }
                AcpStreamEvent::Plan(entries) => {
                    plan = entries.clone();
                    {
                        let mut map = state.active_streams.lock().await;
                        if let Some(entry) = map.get_mut(&chat.id) {
                            if entry.stream_id == stream_id {
                                entry.snapshot.plan = entries.clone();
                                state.events.publish(ServerEvent::ChatPlan {
                                    chat_id: chat.id.clone(),
                                    entries: entries.clone(),
                                });
                            }
                        }
                    }
                    let payload = json!({ "entries": entries }).to_string();
                    emit_sse(&sse_tx, "plan", payload).await;
                }
                AcpStreamEvent::Usage(usage) => {
                    let _ = state.db.set_chat_context_usage(&chat.id, Some(&usage));
                    {
                        let mut map = state.active_streams.lock().await;
                        if let Some(entry) = map.get_mut(&chat.id) {
                            if entry.stream_id == stream_id {
                                entry.snapshot.context_usage = Some(usage.clone());
                                state.events.publish(ServerEvent::ChatUsage {
                                    chat_id: chat.id.clone(),
                                    usage: usage.clone(),
                                });
                            }
                        }
                    }
                    if let Ok(payload) = serde_json::to_string(&usage) {
                        emit_sse(&sse_tx, "usage", payload).await;
                    }
                }
                AcpStreamEvent::Error(err) => {
                    stream_err = Some(err);
                }
            }
        }

        if let Ok(Err(err)) = turn_handle.await {
            if stream_err.is_none() {
                stream_err = Some(err);
            }
        }

        // If the turn ended with buffered narration (e.g. coordinator paused to ask the user a
        // question while the Clank is still live), flush it into the main chat before finishing.
        if let Some(final_chat_text) = clank_router.finish(&accumulated) {
            forward_chat_delta(
                &state,
                &chat.id,
                &stream_id,
                &sse_tx,
                &mut accumulated,
                final_chat_text,
            )
            .await;
        }

        if let Some(err) = stream_err {
            if !accumulated.trim().is_empty()
                || !thoughts.is_empty()
                || !tool_calls.is_empty()
                || !plan.is_empty()
            {
                let _ = state.db.create_message_full(
                    &chat.id,
                    "assistant",
                    &accumulated,
                    Some(&effective_model),
                    vec![],
                    thoughts,
                    tool_calls,
                    plan,
                    vec![],
                );
            }
            {
                let mut map = state.active_streams.lock().await;
                let superseded = match map.get(&chat.id) {
                    Some(entry) if entry.stream_id == stream_id => {
                        map.remove(&chat.id);
                        false
                    }
                    Some(_) => true,
                    None => false,
                };
                if !superseded {
                    state.events.publish(ServerEvent::ChatError {
                        chat_id: chat.id.clone(),
                        error: err.clone(),
                    });
                }
            }
            emit_sse(&sse_tx, "error", json!({ "error": err }).to_string()).await;
            return;
        }

        let final_content = accumulated.trim_end().to_string();
        if !final_content.is_empty()
            || !thoughts.is_empty()
            || !tool_calls.is_empty()
            || !plan.is_empty()
        {
            match state.db.create_message_full(
                &chat.id,
                "assistant",
                &final_content,
                Some(&effective_model),
                vec![],
                thoughts,
                tool_calls,
                plan,
                vec![],
            ) {
                Ok(saved) => {
                    {
                        let mut map = state.active_streams.lock().await;
                        let superseded = match map.get(&chat.id) {
                            Some(entry) if entry.stream_id == stream_id => {
                                map.remove(&chat.id);
                                false
                            }
                            Some(_) => true,
                            None => false,
                        };
                        if !superseded {
                            state.events.publish(ServerEvent::ChatDone {
                                chat_id: chat.id.clone(),
                                message: Some(saved.clone()),
                            });
                        }
                    }
                    if let Ok(data) = serde_json::to_string(&saved) {
                        emit_sse(&sse_tx, "done", data).await;
                    }
                    if chat.parent_chat_id.is_none() && !chat.archived {
                        state.chat_title.schedule(state.clone(), chat.id.clone());
                    }
                }
                Err(e) => {
                    {
                        let mut map = state.active_streams.lock().await;
                        let superseded = match map.get(&chat.id) {
                            Some(entry) if entry.stream_id == stream_id => {
                                map.remove(&chat.id);
                                false
                            }
                            Some(_) => true,
                            None => false,
                        };
                        if !superseded {
                            state.events.publish(ServerEvent::ChatError {
                                chat_id: chat.id.clone(),
                                error: e.clone(),
                            });
                        }
                    }
                    emit_sse(&sse_tx, "error", json!({ "error": e }).to_string()).await;
                }
            }
        } else {
            {
                let mut map = state.active_streams.lock().await;
                let superseded = match map.get(&chat.id) {
                    Some(entry) if entry.stream_id == stream_id => {
                        map.remove(&chat.id);
                        false
                    }
                    Some(_) => true,
                    None => false,
                };
                if !superseded {
                    state.events.publish(ServerEvent::ChatDone {
                        chat_id: chat.id.clone(),
                        message: None,
                    });
                }
            }
            emit_sse(&sse_tx, "done", "null".to_string()).await;
        }
    });
}

async fn spawn_sse_chat_stream(
    state: AppState,
    chat: Chat,
    initial_user_msg: Option<ChatMessage>,
    updated_chat: Option<Chat>,
    effective_model: String,
    effective_agent_id: String,
    attached_context_items: Vec<AttachedContextItem>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (sse_tx, sse_rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    let (stream_id, cancel_rx, initial_snapshot) = insert_active_stream(&state, &chat).await;

    spawn_chat_stream_task(
        state,
        chat,
        initial_user_msg,
        updated_chat,
        effective_model,
        effective_agent_id,
        attached_context_items,
        stream_id,
        cancel_rx,
        initial_snapshot,
        Some(sse_tx),
    );

    Sse::new(ReceiverStream::new(sse_rx))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn send_chat_message(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    Path(id): Path<String>,
    Json(req): Json<SendChatMessageReq>,
) -> Response {
    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if let Err(resp) = enforce_agent_chat_ownership(auth_ext.as_ref(), &chat) {
        return resp;
    }

    if req.content.trim().is_empty()
        && req.attachments.is_empty()
        && req.context_items.is_empty()
    {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Message content or attachment is required".into(),
        );
    }

    let (stream_id, cancel_rx, initial_snapshot) =
        match try_register_active_stream(&state, &chat).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };

    let prepared = match prepare_chat_send(&state, chat, req) {
        Ok(p) => p,
        Err(resp) => {
            let mut map = state.active_streams.lock().await;
            if map.get(&id).is_some_and(|e| e.stream_id == stream_id) {
                map.remove(&id);
            }
            return resp;
        }
    };

    let resp_chat = prepared.chat.clone();
    let resp_user_message = prepared.user_message.clone();

    spawn_chat_stream_task(
        state,
        prepared.chat,
        Some(prepared.user_message),
        prepared.updated_chat,
        prepared.effective_model,
        prepared.effective_agent_id,
        prepared.context_items,
        stream_id,
        cancel_rx,
        initial_snapshot,
        None,
    );

    (
        StatusCode::ACCEPTED,
        Json(json!({
            "chat": resp_chat,
            "user_message": resp_user_message,
            "stream_started": true
        })),
    )
        .into_response()
}

async fn stream_chat_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendChatMessageReq>,
) -> Response {
    if req.content.trim().is_empty()
        && req.attachments.is_empty()
        && req.context_items.is_empty()
    {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Message content or attachment is required".into(),
        );
    }

    let chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let prepared = match prepare_chat_send(&state, chat, req) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    spawn_sse_chat_stream(
        state,
        prepared.chat,
        Some(prepared.user_message),
        prepared.updated_chat,
        prepared.effective_model,
        prepared.effective_agent_id,
        prepared.context_items,
    )
    .await
    .into_response()
}

async fn regenerate_chat_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RegenerateReq>,
) -> Response {
    let mut chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if let Err(e) = state.db.delete_last_assistant_message(&chat.id) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let requested_model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let effective_model = requested_model
        .clone()
        .unwrap_or_else(|| chat.model.clone());

    let mut updated_chat = None;
    if let Some(m) = requested_model {
        if m != chat.model {
            if let Ok(Some(c)) = state.db.update_chat(
                &chat.id,
                UpdateChatReq {
                    model: Some(m),
                    ..Default::default()
                },
            ) {
                chat = c.clone();
                updated_chat = Some(c);
            }
        }
    }

    let effective_agent_id = chat.agent_id.clone();
    spawn_sse_chat_stream(
        state,
        chat,
        None,
        updated_chat,
        effective_model,
        effective_agent_id,
        vec![],
    )
    .await
    .into_response()
}

// ============================================================================
// External Integrations (Linear, Slack, Browser) + Approval Gate
// ============================================================================

#[derive(Deserialize, Default)]
struct ApprovalFlagQuery {
    #[serde(default)]
    require_approval: bool,
}

fn should_require_approval(
    auth: &AuthContext,
    headers: &HeaderMap,
    query_flag: bool,
) -> bool {
    if matches!(auth, AuthContext::AgentSession(_)) {
        return true;
    }
    if query_flag {
        return true;
    }
    headers
        .get("x-require-approval")
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            let l = s.trim().to_ascii_lowercase();
            l == "true" || l == "1" || l == "yes"
        })
        .unwrap_or(false)
}

fn auth_chat_id(auth: &AuthContext) -> Option<String> {
    match auth {
        AuthContext::AgentSession(info) => Some(info.chat_id.clone()),
        AuthContext::UiClient => None,
    }
}

async fn external_integrations_status(State(state): State<AppState>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let status = state.external.status(&settings);
    Json(status).into_response()
}

#[derive(Deserialize, Default)]
struct LinearIssuesQuery {
    q: Option<String>,
    status: Option<String>,
}

async fn list_linear_issues(
    State(state): State<AppState>,
    Query(q): Query<LinearIssuesQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match state
        .external
        .list_linear_issues(q.q.as_deref(), q.status.as_deref(), &settings)
        .await
    {
        Ok(issues) => Json(json!({ "issues": issues })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn get_linear_issue(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match state.external.get_linear_issue(&id, &settings).await {
        Ok(issue) => Json(json!({ "issue": issue })).into_response(),
        Err(e) if e.contains("not found") => err_resp(StatusCode::NOT_FOUND, e),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn add_linear_comment(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    headers: HeaderMap,
    Query(flag): Query<ApprovalFlagQuery>,
    Path(id): Path<String>,
    Json(req): Json<LinearCommentReq>,
) -> Response {
    let auth = auth_ext
        .map(|Extension(a)| a)
        .unwrap_or(AuthContext::UiClient);
    let settings = state.db.get_settings().unwrap_or_default();

    let (body_to_send, edited) = if should_require_approval(&auth, &headers, flag.require_approval) {
        let payload = json!({
            "issue_id": id,
            "body": req.body,
        });
        let summary = format!("Add comment to Linear issue {id}");
        match state
            .approval_gate
            .request_approval(
                &state.db,
                &state.events,
                auth_chat_id(&auth),
                "linear",
                "linear.comment",
                summary,
                payload,
            )
            .await
        {
            Ok(ApprovalOutcome::Approved {
                edited, payload, ..
            }) => {
                let final_body = payload
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or(&req.body)
                    .to_string();
                (final_body, edited)
            }
            Ok(ApprovalOutcome::Rejected { reason, .. }) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "Rejected by user", "reason": reason })),
                )
                    .into_response();
            }
            Ok(ApprovalOutcome::TimedOut { .. }) => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "Approval request timed out", "reason": "Timed out" })),
                )
                    .into_response();
            }
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        }
    } else {
        (req.body, false)
    };

    match state
        .external
        .add_linear_comment(&id, &body_to_send, &settings)
        .await
    {
        Ok(comment) => Json(json!({
            "approved": true,
            "edited": edited,
            "issue_id": id,
            "comment": comment,
        }))
        .into_response(),
        Err(e) if e.contains("not found") => err_resp(StatusCode::NOT_FOUND, e),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_linear_issue(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    headers: HeaderMap,
    Query(flag): Query<ApprovalFlagQuery>,
    Path(id): Path<String>,
    Json(req): Json<LinearUpdateReq>,
) -> Response {
    let auth = auth_ext
        .map(|Extension(a)| a)
        .unwrap_or(AuthContext::UiClient);
    let settings = state.db.get_settings().unwrap_or_default();

    let (update_to_apply, edited) =
        if should_require_approval(&auth, &headers, flag.require_approval) {
            let payload = json!({
                "issue_id": id,
                "title": req.title,
                "status": req.status,
                "priority": req.priority,
                "description": req.description,
            });
            let summary = format!("Update Linear issue {id}");
            match state
                .approval_gate
                .request_approval(
                    &state.db,
                    &state.events,
                    auth_chat_id(&auth),
                    "linear",
                    "linear.update",
                    summary,
                    payload,
                )
                .await
            {
                Ok(ApprovalOutcome::Approved {
                    edited, payload, ..
                }) => {
                    let parsed =
                        serde_json::from_value::<LinearUpdateReq>(payload).unwrap_or(req);
                    (parsed, edited)
                }
                Ok(ApprovalOutcome::Rejected { reason, .. }) => {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({ "error": "Rejected by user", "reason": reason })),
                    )
                        .into_response();
                }
                Ok(ApprovalOutcome::TimedOut { .. }) => {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({ "error": "Approval request timed out", "reason": "Timed out" })),
                    )
                        .into_response();
                }
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        } else {
            (req, false)
        };

    match state
        .external
        .update_linear_issue(&id, update_to_apply, &settings)
        .await
    {
        Ok(issue) => Json(json!({
            "approved": true,
            "edited": edited,
            "issue": issue,
        }))
        .into_response(),
        Err(e) if e.contains("not found") => err_resp(StatusCode::NOT_FOUND, e),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn list_slack_channels(State(state): State<AppState>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match state.external.list_slack_channels(&settings).await {
        Ok(channels) => Json(json!({ "channels": channels })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Deserialize, Default)]
struct SlackHistoryQuery {
    thread_ts: Option<String>,
    limit: Option<usize>,
}

async fn get_slack_history(
    State(state): State<AppState>,
    Path(channel): Path<String>,
    Query(q): Query<SlackHistoryQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match state
        .external
        .get_slack_history(&channel, q.thread_ts.as_deref(), q.limit.unwrap_or(50), &settings)
        .await
    {
        Ok((channel_id, messages)) => Json(json!({
            "channel": channel_id,
            "messages": messages,
        }))
        .into_response(),
        Err(e) if e.contains("not found") => err_resp(StatusCode::NOT_FOUND, e),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn post_slack_message(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    headers: HeaderMap,
    Query(flag): Query<ApprovalFlagQuery>,
    Json(req): Json<SlackPostReq>,
) -> Response {
    let auth = auth_ext
        .map(|Extension(a)| a)
        .unwrap_or(AuthContext::UiClient);
    let settings = state.db.get_settings().unwrap_or_default();

    let (channel_to_send, text_to_send, thread_to_send, edited) =
        if should_require_approval(&auth, &headers, flag.require_approval) {
            let payload = json!({
                "channel": req.channel,
                "text": req.text,
                "thread_ts": req.thread_ts,
            });
            let summary = format!("Post message to Slack channel {}", req.channel);
            match state
                .approval_gate
                .request_approval(
                    &state.db,
                    &state.events,
                    auth_chat_id(&auth),
                    "slack",
                    "slack.post",
                    summary,
                    payload,
                )
                .await
            {
                Ok(ApprovalOutcome::Approved {
                    edited, payload, ..
                }) => {
                    let ch = payload
                        .get("channel")
                        .and_then(Value::as_str)
                        .unwrap_or(&req.channel)
                        .to_string();
                    let txt = payload
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or(&req.text)
                        .to_string();
                    let th = payload
                        .get("thread_ts")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or(req.thread_ts);
                    (ch, txt, th, edited)
                }
                Ok(ApprovalOutcome::Rejected { reason, .. }) => {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({ "error": "Rejected by user", "reason": reason })),
                    )
                        .into_response();
                }
                Ok(ApprovalOutcome::TimedOut { .. }) => {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({ "error": "Approval request timed out", "reason": "Timed out" })),
                    )
                        .into_response();
                }
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        } else {
            (req.channel, req.text, req.thread_ts, false)
        };

    match state
        .external
        .post_slack_message(
            &channel_to_send,
            &text_to_send,
            thread_to_send.as_deref(),
            &settings,
        )
        .await
    {
        Ok((channel_id, message)) => Json(json!({
            "approved": true,
            "edited": edited,
            "channel": channel_id,
            "message": message,
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn capture_browser_screenshot(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(mut req): Json<BrowserCaptureReq>,
) -> Response {
    if req.chat_id.as_deref().map(str::trim).unwrap_or("").is_empty() {
        if let Some(Extension(AuthContext::AgentSession(info))) = auth_ext {
            req.chat_id = Some(info.chat_id);
        }
    }
    match state
        .external
        .capture_browser_screenshot(&state.db, &state.events, req)
        .await
    {
        Ok(shot) => (StatusCode::CREATED, Json(shot)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize, Default)]
struct ScreenshotsQuery {
    chat_id: Option<String>,
}

async fn list_browser_screenshots(
    State(state): State<AppState>,
    Query(q): Query<ScreenshotsQuery>,
) -> Response {
    match state.db.list_screenshots(q.chat_id.as_deref()) {
        Ok(shots) => Json(shots).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn install_browser_playwright(State(state): State<AppState>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match state.external.install_playwright(&settings).await {
        Ok(status) => Json(status).into_response(),
        Err(e) if e.contains("already in progress") => err_resp(StatusCode::CONFLICT, e),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ============================================================================
// Attachments
// ============================================================================

fn sanitize_attachment_filename(filename: &str) -> Result<&str, String> {
    if filename.is_empty() || filename.len() > 200 {
        return Err("Invalid filename".into());
    }
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return Err("Invalid filename".into());
    }
    if !filename
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("Invalid filename".into());
    }
    if filename.starts_with('.') {
        return Err("Invalid filename".into());
    }
    Ok(filename)
}

#[derive(Deserialize)]
struct RawAttachmentQuery {
    name: Option<String>,
    mime: Option<String>,
}

async fn save_attachment_bytes(
    state: &AppState,
    name: String,
    mime: String,
    bytes: &[u8],
) -> Response {
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return err_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Attachment exceeds maximum allowed size of {} MB",
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            ),
        );
    }
    let ext = name
        .rsplit('.')
        .next()
        .filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin");
    let id = format!("att-{}", Uuid::new_v4());
    let filename = format!("{id}.{ext}");
    let path = state.db.attachments_dir.join(&filename);
    if let Err(e) = tokio::fs::write(&path, bytes).await {
        return err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Write failed: {e}"),
        );
    }
    let is_image = mime.starts_with("image/");
    let att = Attachment {
        id,
        filename: filename.clone(),
        original_name: name,
        mime,
        size: bytes.len() as u64,
        url: format!("/api/attachments/{filename}"),
        is_image,
        created_at: Utc::now().to_rfc3339(),
    };
    (StatusCode::CREATED, Json(att)).into_response()
}

async fn upload_attachment(
    State(state): State<AppState>,
    Json(req): Json<UploadAttachmentReq>,
) -> Response {
    let raw_b64 = req.base64;
    let bytes = match tokio::task::spawn_blocking(move || STANDARD.decode(raw_b64.trim())).await {
        Ok(Ok(b)) => b,
        Ok(Err(e)) => return err_resp(StatusCode::BAD_REQUEST, format!("Invalid base64: {e}")),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Decode failed: {e}")),
    };
    save_attachment_bytes(&state, req.name, req.mime, &bytes).await
}

async fn upload_attachment_raw(
    State(state): State<AppState>,
    Query(q): Query<RawAttachmentQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let name = q
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("attachment")
        .to_string();
    let mime = q
        .mime
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("application/octet-stream")
        .to_string();
    save_attachment_bytes(&state, name, mime, &body).await
}

async fn serve_attachment(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Response {
    let safe_name = match sanitize_attachment_filename(&filename) {
        Ok(n) => n,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    let path = state.db.attachments_dir.join(safe_name);
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(_) => return err_resp(StatusCode::NOT_FOUND, "Attachment not found".into()),
    };
    let ext = safe_name.rsplit('.').next().unwrap_or("").to_lowercase();
    let (mime, force_download) = match ext.as_str() {
        "png" => ("image/png", false),
        "jpg" | "jpeg" => ("image/jpeg", false),
        "gif" => ("image/gif", false),
        "webp" => ("image/webp", false),
        "svg" => ("image/svg+xml", true),
        "html" | "htm" => ("text/html; charset=utf-8", true),
        "pdf" => ("application/pdf", false),
        "txt" | "md" | "rs" => ("text/plain; charset=utf-8", false),
        "ts" => ("text/typescript; charset=utf-8", false),
        "js" => ("text/javascript; charset=utf-8", false),
        "csv" => ("text/csv; charset=utf-8", false),
        "json" => ("application/json", false),
        _ => ("application/octet-stream", true),
    };

    let mut resp = (
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox".to_string(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response();

    if force_download {
        if let Ok(val) = format!("attachment; filename=\"{safe_name}\"").parse() {
            resp.headers_mut().insert(header::CONTENT_DISPOSITION, val);
        }
    }
    resp
}

async fn delete_attachment(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Response {
    let safe_name = match sanitize_attachment_filename(&filename) {
        Ok(n) => n,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    let path = state.db.attachments_dir.join(safe_name);
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Json(json!({ "deleted": true })).into_response(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            err_resp(StatusCode::NOT_FOUND, "Attachment not found".into())
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Delete failed: {e}")),
    }
}

// ============================================================================
// Projects
// ============================================================================

async fn list_projects(State(state): State<AppState>) -> Response {
    match state.db.list_projects() {
        Ok(projects) => Json(projects).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_project(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_project(&id) {
        Ok(Some(p)) => Json(p).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_project(
    State(state): State<AppState>,
    Json(req): Json<CreateProjectReq>,
) -> Response {
    match state.db.create_project(req) {
        Ok(p) => (StatusCode::CREATED, Json(p)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateProjectReq>,
) -> Response {
    match state.db.update_project(&id, req) {
        Ok(Some(p)) => Json(p).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_project(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_project(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_project_git_branches(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let proj = match state.db.get_project(&id) {
        Ok(Some(p)) => p,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let trimmed = proj.path.trim();
    if trimmed.is_empty() {
        return Json(ProjectGitBranchesResponse {
            is_git_repo: false,
            repo_root: None,
            current_branch: None,
            branches: vec![],
            error: Some("Project has no folder path".to_string()),
        })
        .into_response();
    }
    let res = git_diff::list_git_branches(std::path::Path::new(trimmed)).await;
    Json(res).into_response()
}

fn detect_project_claude_artifacts(root: &std::path::Path) -> ProjectArtifactHintResponse {
    const CANDIDATES: &[&str] = &["AGENTS.md", "CLAUDE.md", ".claude/CLAUDE.md"];
    for rel in CANDIDATES {
        let p = root.join(rel);
        let Ok(content) = std::fs::read_to_string(&p) else {
            continue;
        };
        let lower = content.to_ascii_lowercase();
        if lower.contains("claude.ai/artifact")
            || lower.contains("claude design")
            || lower.contains("claude artifact")
            || (lower.contains("artifact")
                && (lower.contains("design")
                    || lower.contains("prototype")
                    || lower.contains("mockup")))
        {
            return ProjectArtifactHintResponse {
                uses_claude_artifacts: true,
                source: Some((*rel).to_string()),
            };
        }
    }
    ProjectArtifactHintResponse {
        uses_claude_artifacts: false,
        source: None,
    }
}

async fn get_project_artifact_hint(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let proj = match state.db.get_project(&id) {
        Ok(Some(p)) => p,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let trimmed = proj.path.trim();
    if trimmed.is_empty() {
        return Json(ProjectArtifactHintResponse {
            uses_claude_artifacts: false,
            source: None,
        })
        .into_response();
    }
    Json(detect_project_claude_artifacts(std::path::Path::new(trimmed))).into_response()
}

#[derive(Debug, Deserialize, Default)]
struct ListClaudeDesktopHandoffsQuery {
    #[serde(default)]
    include_archived: bool,
}

async fn list_claude_desktop_handoffs(
    State(state): State<AppState>,
    Query(query): Query<ListClaudeDesktopHandoffsQuery>,
) -> Response {
    match state.db.list_claude_desktop_handoffs(query.include_archived) {
        Ok(handoffs) => Json(json!({ "handoffs": handoffs })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_claude_desktop_handoff(
    State(state): State<AppState>,
    Json(req): Json<CreateClaudeDesktopHandoffReq>,
) -> Response {
    match state.db.create_claude_desktop_handoff(req) {
        Ok(handoff) => (StatusCode::CREATED, Json(handoff)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_claude_desktop_handoff(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateClaudeDesktopHandoffReq>,
) -> Response {
    match state.db.update_claude_desktop_handoff(&id, req) {
        Ok(Some(handoff)) => Json(handoff).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Claude Desktop handoff not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_claude_desktop_handoff(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_claude_desktop_handoff(&id) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Claude Desktop handoff not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ============================================================================
// Settings & Search
// ============================================================================

async fn get_settings(State(state): State<AppState>) -> Response {
    match state.db.get_settings() {
        Ok(s) => Json(s).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn patch_settings(
    State(state): State<AppState>,
    Json(req): Json<PatchSettingsReq>,
) -> Response {
    match state.db.patch_settings(req) {
        Ok(s) => Json(s).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}

async fn search(State(state): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    match state.db.search(&q.q) {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ============================================================================
// Integrations (Antigravity ACP & Claude Code)
// ============================================================================

#[derive(Deserialize, Default)]
struct RefreshQuery {
    #[serde(default)]
    refresh: bool,
}

async fn integrations_status(State(state): State<AppState>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let status = integrations::check_all_integrations(&settings).await;
    Json(status).into_response()
}

async fn setup_status(State(state): State<AppState>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    Json(crate::setup::status(&settings).await).into_response()
}

async fn setup_install(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Err(e) = crate::setup::start_install(&id) {
        let code = if e.contains("already installing") {
            StatusCode::CONFLICT
        } else {
            StatusCode::BAD_REQUEST
        };
        return err_resp(code, e);
    }
    let settings = state.db.get_settings().unwrap_or_default();
    Json(crate::setup::status(&settings).await).into_response()
}

async fn setup_sign_in(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match crate::setup::open_sign_in(&id, &settings, &state.data_dir).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn integrations_models(
    State(state): State<AppState>,
    Query(q): Query<RefreshQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let res = integrations::fetch_all_integration_models(&settings, q.refresh).await;
    Json(res).into_response()
}

async fn test_integration(
    State(state): State<AppState>,
    Json(req): Json<TestIntegrationReq>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    match integrations::test_integration(&settings, &req.integration).await {
        Ok(check) => Json(check).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn antigravity_usage(
    State(state): State<AppState>,
    Query(q): Query<RefreshQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let res = integrations::fetch_antigravity_usage(&settings, q.refresh).await;
    Json(res).into_response()
}

async fn claude_usage(
    State(state): State<AppState>,
    Query(q): Query<RefreshQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let res = state.acp_manager.fetch_claude_usage(&settings, q.refresh).await;
    Json(res).into_response()
}

#[derive(Deserialize, Default)]
struct ListSkillsQuery {
    #[serde(default)]
    chat_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    refresh: bool,
}

/// A chat's worktree, else its project's folder, else the configured working directory.
fn resolve_request_workspace(
    chat: Option<&Chat>,
    project: Option<&Project>,
    settings: &AppSettings,
) -> PathBuf {
    chat
        .and_then(|c| c.worktree_path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| {
            project
                .map(|p| p.path.trim())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_dir())
        })
        .or_else(|| {
            let configured = settings.antigravity_working_dir.trim();
            (!configured.is_empty())
                .then(|| PathBuf::from(configured))
                .filter(|p| p.is_dir())
        })
        .or_else(|| std::env::current_dir().ok().filter(|p| p.is_dir()))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug, Deserialize)]
struct McpSignInCheckReq {
    #[serde(default)]
    chat_id: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
}

async fn get_mcp_sign_ins(State(state): State<AppState>) -> Response {
    Json(state.mcp_sign_ins.snapshot().await).into_response()
}

async fn check_mcp_sign_ins(
    State(state): State<AppState>,
    Json(req): Json<McpSignInCheckReq>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();
    let chat = req
        .chat_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|id| state.db.get_chat(id).ok().flatten());
    let project = req
        .project_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| chat.as_ref().and_then(|c| c.project_id.clone()))
        .and_then(|id| state.db.get_project(&id).ok().flatten());
    let workspace = resolve_request_workspace(chat.as_ref(), project.as_ref(), &settings);
    match state.mcp_sign_ins.check(&workspace, &settings).await {
        Ok(snapshot) => Json(snapshot).into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": e }))).into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct McpSignInServerReq {
    server: String,
}

async fn start_mcp_sign_in(
    State(state): State<AppState>,
    Json(req): Json<McpSignInServerReq>,
) -> Response {
    match state.mcp_sign_ins.start(&req.server).await {
        Ok(url) => Json(json!({ "url": url })).into_response(),
        Err(e) => (StatusCode::CONFLICT, Json(json!({ "error": e }))).into_response(),
    }
}

async fn skip_mcp_sign_in(
    State(state): State<AppState>,
    Json(req): Json<McpSignInServerReq>,
) -> Response {
    match state.mcp_sign_ins.skip(&req.server).await {
        Ok(()) => Json(state.mcp_sign_ins.snapshot().await).into_response(),
        Err(e) => (StatusCode::CONFLICT, Json(json!({ "error": e }))).into_response(),
    }
}

async fn list_skills(
    State(state): State<AppState>,
    Query(q): Query<ListSkillsQuery>,
) -> Response {
    let settings = state.db.get_settings().unwrap_or_default();

    let chat = q
        .chat_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|id| state.db.get_chat(id).ok().flatten());

    let effective_project_id = q
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| chat.as_ref().and_then(|c| c.project_id.clone()));

    let project = effective_project_id
        .as_deref()
        .and_then(|id| state.db.get_project(id).ok().flatten());

    let effective_agent_id = q
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| chat.as_ref().map(|c| c.agent_id.clone()));

    let workspace_dir = resolve_request_workspace(chat.as_ref(), project.as_ref(), &settings);

    let mut res = state
        .acp_manager
        .get_available_commands(
            effective_agent_id.as_deref(),
            &workspace_dir,
            &settings,
            q.refresh,
        )
        .await;
    res.skills = crate::skills::merge_builtin_skills(res.skills);

    Json(res).into_response()
}

// ---------------------------------------------------------------------------
// Interactive PTY Terminals
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ListTerminalsQuery {
    chat_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TerminalInputReq {
    data: String,
}

#[derive(Debug, Deserialize)]
struct TerminalResizeReq {
    cols: u16,
    rows: u16,
}

fn resolve_terminal_cwd_for_chat(state: &AppState, chat_id: Option<&str>) -> Option<String> {
    let cid = chat_id.map(str::trim).filter(|s| !s.is_empty());
    let chat = cid.and_then(|id| state.db.get_chat(id).ok().flatten());
    if let Some(wt) = chat
        .as_ref()
        .and_then(|c| c.worktree_path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty() && std::path::Path::new(s).is_dir())
    {
        return Some(wt.to_string());
    }
    if let Some(pid) = chat.as_ref().and_then(|c| c.project_id.as_deref()) {
        if let Ok(Some(proj)) = state.db.get_project(pid) {
            let p = proj.path.trim();
            if !p.is_empty() && std::path::Path::new(p).is_dir() {
                return Some(p.to_string());
            }
        }
    }
    if let Ok(settings) = state.db.get_settings() {
        let dir = settings.antigravity_working_dir.trim();
        if !dir.is_empty() && std::path::Path::new(dir).is_dir() {
            return Some(dir.to_string());
        }
    }
    None
}

async fn list_terminals(
    State(state): State<AppState>,
    Query(q): Query<ListTerminalsQuery>,
) -> impl IntoResponse {
    let sessions = state.terminals.list_sessions(q.chat_id.as_deref()).await;
    Json(json!({ "sessions": sessions })).into_response()
}

async fn create_terminal(
    State(state): State<AppState>,
    Json(mut req): Json<CreateTerminalReq>,
) -> impl IntoResponse {
    let has_cwd = req
        .cwd
        .as_deref()
        .map(str::trim)
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    if !has_cwd {
        req.cwd = resolve_terminal_cwd_for_chat(&state, req.chat_id.as_deref());
    }
    match state.terminals.create_session(req).await {
        Ok(info) => (StatusCode::CREATED, Json(info)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_terminal_buffer(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match state.terminals.get_buffer(&id).await {
        Some(buf) => Json(buf).into_response(),
        None => err_resp(StatusCode::NOT_FOUND, "Terminal session not found".into()),
    }
}

async fn write_terminal_input(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<TerminalInputReq>,
) -> impl IntoResponse {
    match state.terminals.write_input(&id, req.data.as_bytes()).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn resize_terminal(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<TerminalResizeReq>,
) -> impl IntoResponse {
    match state.terminals.resize(&id, req.cols, req.rows).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_terminal(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if state.terminals.delete_session(&id).await {
        Json(json!({ "ok": true })).into_response()
    } else {
        err_resp(StatusCode::NOT_FOUND, "Terminal session not found".into())
    }
}

// ============================================================================
// UI State & Command Bridge
// ============================================================================

async fn get_ui_state(State(state): State<AppState>) -> Response {
    let snapshot = state.ui_state.read().await.clone();
    Json(snapshot).into_response()
}

async fn post_ui_state(
    State(state): State<AppState>,
    Json(mut snapshot): Json<UiStateSnapshot>,
) -> Response {
    if snapshot
        .updated_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_none()
    {
        snapshot.updated_at = Some(Utc::now().to_rfc3339());
    }
    {
        let mut guard = state.ui_state.write().await;
        *guard = snapshot.clone();
    }
    Json(snapshot).into_response()
}

async fn post_ui_command(
    State(state): State<AppState>,
    Json(req): Json<UiCommandReq>,
) -> Response {
    let validated = match normalize_and_validate_ui_command(req) {
        Ok(cmd) => cmd,
        Err(msg) => return err_resp(StatusCode::BAD_REQUEST, msg),
    };
    state
        .events
        .publish(ServerEvent::UiCommand(validated.clone()));
    Json(json!({ "ok": true, "command": validated })).into_response()
}

const CLANK_STATUS_THROTTLE: Duration = Duration::from_millis(250);

/// Routes intermediate coordinator narration emitted while a chat has a `live` Clank
/// into that Clank's top-level live status instead of spamming the main chat transcript.
/// Text followed by a tool call is dropped from chat; final text emitted when the turn
/// ends (e.g. a question for the user or the final summary) is forwarded to chat normally.
#[derive(Default)]
struct ClankNarrationRouter {
    buffer: String,
    last_published_text: String,
    last_published_at: Option<Instant>,
    needs_paragraph_break: bool,
}

impl ClankNarrationRouter {
    fn on_delta(
        &mut self,
        text: &str,
        live_clank: Option<&SwarmInstance>,
        now: Instant,
        accumulated_chat: &str,
    ) -> Option<String> {
        if let Some(clank) = live_clank {
            self.buffer.push_str(text);
            let trimmed = self.buffer.trim();
            if !trimmed.is_empty() && trimmed != self.last_published_text {
                let due = self
                    .last_published_at
                    .map(|t| now.duration_since(t) >= CLANK_STATUS_THROTTLE)
                    .unwrap_or(true);
                if due {
                    let _ = clank.set_live_status(trimmed, "coordinator");
                    self.last_published_text = trimmed.to_string();
                    self.last_published_at = Some(now);
                }
            }
            return None;
        }

        let combined = if self.buffer.is_empty() {
            text.to_string()
        } else {
            let mut out = std::mem::take(&mut self.buffer);
            out.push_str(text);
            self.last_published_text.clear();
            self.last_published_at = None;
            out
        };

        Some(self.with_paragraph_break_if_needed(combined, accumulated_chat))
    }

    fn on_tool_call(&mut self, live_clank: Option<&SwarmInstance>) {
        // Agents stream each text block between tool calls without its own
        // separator, so without this break consecutive blocks run together.
        self.needs_paragraph_break = true;
        if self.buffer.is_empty() {
            return;
        }
        let buffered = std::mem::take(&mut self.buffer);
        let trimmed = buffered.trim();
        if let (Some(clank), false) = (live_clank, trimmed.is_empty()) {
            if trimmed != self.last_published_text {
                let _ = clank.set_live_status(trimmed, "coordinator");
            }
        }
        self.last_published_text.clear();
        self.last_published_at = None;
    }

    fn finish(&mut self, accumulated_chat: &str) -> Option<String> {
        if self.buffer.is_empty() {
            return None;
        }
        let taken = std::mem::take(&mut self.buffer);
        self.last_published_text.clear();
        self.last_published_at = None;
        if taken.trim().is_empty() {
            return None;
        }
        Some(self.with_paragraph_break_if_needed(taken, accumulated_chat))
    }

    fn with_paragraph_break_if_needed(&mut self, text: String, accumulated_chat: &str) -> String {
        if !self.needs_paragraph_break || text.trim().is_empty() {
            return text;
        }
        self.needs_paragraph_break = false;
        if !accumulated_chat.trim().is_empty()
            && !accumulated_chat.ends_with('\n')
            && !text.starts_with('\n')
            && !text.trim().is_empty()
        {
            format!("\n\n{text}")
        } else {
            text
        }
    }
}

async fn forward_chat_delta(
    state: &AppState,
    chat_id: &str,
    stream_id: &str,
    sse_tx: &Option<mpsc::Sender<Result<Event, Infallible>>>,
    accumulated: &mut String,
    text: String,
) {
    accumulated.push_str(&text);
    {
        let mut map = state.active_streams.lock().await;
        if let Some(entry) = map.get_mut(chat_id) {
            if entry.stream_id == stream_id {
                entry.snapshot.content.push_str(&text);
                state.events.publish(ServerEvent::ChatDelta {
                    chat_id: chat_id.to_string(),
                    text: text.clone(),
                });
            }
        }
    }
    let payload = json!({ "text": text }).to_string();
    emit_sse(sse_tx, "delta", payload).await;
}

#[cfg(test)]
mod clank_narration_router_tests {
    use super::*;
    use crate::swarm::types::CreateSwarmRequest;

    #[test]
    fn routes_intermediate_narration_to_clank_and_keeps_final_summary_in_chat() {
        let tmp = std::env::temp_dir().join(format!(
            "clankers-router-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let mgr = SwarmManager::new_for_test(tmp.clone(), 47821, EventHub::new(), SessionTokenStore::new());

        let mut router = ClankNarrationRouter::default();
        let mut chat = String::new();
        let t0 = Instant::now();

        // 1. Before Clank exists, normal text streams to chat.
        if let Some(out) = router.on_delta("Starting Clank.", None, t0, &chat) {
            chat.push_str(&out);
        }
        assert_eq!(chat, "Starting Clank.");

        // 2. Clank becomes live for this chat.
        mgr.create_swarm(CreateSwarmRequest {
            title: "Ship fixes".into(),
            id: Some("clank-r1".into()),
            repo_root: Some(tmp.to_string_lossy().to_string()),
            chat_id: Some("chat-r1".into()),
            stall_secs: 0,
        })
        .unwrap();
        let live = mgr.live_for_chat("chat-r1").unwrap();

        // 3. Intermediate narration split across two fast chunks is NOT sent to chat.
        assert!(router
            .on_delta("Waiting on NEX-119", Some(&live), t0, &chat)
            .is_none());
        assert!(router
            .on_delta(" and NEX-142 lanes.", Some(&live), t0 + Duration::from_millis(20), &chat)
            .is_none());
        // Tool call flushes the complete text to Clank live_status and drops it from chat.
        router.on_tool_call(Some(&live));
        assert_eq!(chat, "Starting Clank.");
        assert_eq!(
            live.store
                .get_meta()
                .unwrap()
                .live_status
                .as_ref()
                .map(|s| s.text.as_str()),
            Some("Waiting on NEX-119 and NEX-142 lanes.")
        );

        // 4. Second update replaces the first in place.
        assert!(router
            .on_delta(
                "Cross-family reviewers checking final diff.",
                Some(&live),
                t0 + Duration::from_secs(1),
                &chat
            )
            .is_none());
        router.on_tool_call(Some(&live));
        assert_eq!(chat, "Starting Clank.");
        assert_eq!(
            live.store
                .get_meta()
                .unwrap()
                .live_status
                .as_ref()
                .map(|s| s.text.as_str()),
            Some("Cross-family reviewers checking final diff.")
        );

        // 5. Clank finishes -> final summary flows into chat with a clean paragraph break.
        live.stop();
        assert!(mgr.live_for_chat("chat-r1").is_none());
        if let Some(out) = router.on_delta("All lanes integrated and verified.", None, t0 + Duration::from_secs(2), &chat) {
            chat.push_str(&out);
        }
        assert!(router.finish(&chat).is_none());
        assert_eq!(chat, "Starting Clank.\n\nAll lanes integrated and verified.");

        mgr.shutdown_all();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn flushes_final_question_to_chat_if_turn_ends_while_clank_is_still_live() {
        let tmp = std::env::temp_dir().join(format!(
            "clankers-router-question-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let mgr = SwarmManager::new_for_test(tmp.clone(), 47821, EventHub::new(), SessionTokenStore::new());
        mgr.create_swarm(CreateSwarmRequest {
            title: "Question test".into(),
            id: Some("clank-q1".into()),
            repo_root: Some(tmp.to_string_lossy().to_string()),
            chat_id: Some("chat-q1".into()),
            stall_secs: 0,
        })
        .unwrap();
        let live = mgr.live_for_chat("chat-q1").unwrap();

        let mut router = ClankNarrationRouter::default();
        let chat = String::new();
        let t0 = Instant::now();

        // Intermediate status before a tool call -> intercepted.
        assert!(router
            .on_delta("Running checks.", Some(&live), t0, &chat)
            .is_none());
        router.on_tool_call(Some(&live));
        assert!(chat.is_empty());

        // Coordinator emits a question and ends its turn (no subsequent tool call).
        assert!(router
            .on_delta("Should we keep the legacy route?", Some(&live), t0 + Duration::from_secs(1), &chat)
            .is_none());
        let final_out = router.finish(&chat);
        assert_eq!(final_out.as_deref(), Some("Should we keep the legacy route?"));

        mgr.shutdown_all();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn separates_text_blocks_around_tool_calls_without_a_clank() {
        let mut router = ClankNarrationRouter::default();
        let mut chat = String::new();
        let t0 = Instant::now();

        chat.push_str(&router.on_delta("Checking servers.", None, t0, &chat).unwrap());
        router.on_tool_call(None);
        router.on_tool_call(None);
        chat.push_str(&router.on_delta(" ", None, t0, &chat).unwrap());
        chat.push_str(&router.on_delta("Building the check.", None, t0, &chat).unwrap());

        assert_eq!(chat, "Checking servers. \n\nBuilding the check.");
    }

    #[tokio::test]
    async fn dev_reload_prepare_cancels_active_streams_and_writes_handoff() {
        let tmp = std::env::temp_dir().join(format!("clankers-dev-reload-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let db = Database::open(&tmp).unwrap();
        let agents = AgentRegistry::open(&tmp).unwrap();
        let state = AppState::new_with_data_dir(db, agents, tmp.clone(), 0);

        let chat = state
            .db
            .create_chat(serde_json::from_value(json!({ "title": "Reload Test" })).unwrap())
            .unwrap();

        let (stream_id, cancel_rx, _) = insert_active_stream(&state, &chat).await;
        let state_bg = state.clone();
        let chat_id_bg = chat.id.clone();
        let drain_task = tokio::spawn(async move {
            let _ = cancel_rx.await;
            let mut map = state_bg.active_streams.lock().await;
            if map.get(&chat_id_bg).is_some_and(|e| e.stream_id == stream_id) {
                map.remove(&chat_id_bg);
            }
        });

        let resp = prepare_dev_reload(State(state.clone()), None).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 1024 * 64)
            .await
            .unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["paused_chats"], json!([chat.id]));
        assert_eq!(json["paused_swarm_workers"], json!([]));

        drain_task.await.unwrap();
        assert!(state.active_streams.lock().await.is_empty());

        let handoff_path = dev_reload_handoff_path(&tmp);
        assert!(handoff_path.exists());
        let saved: DevReloadHandoff =
            serde_json::from_str(&std::fs::read_to_string(&handoff_path).unwrap()).unwrap();
        assert_eq!(saved.chat_ids, vec![chat.id.clone()]);

        // Calling prepare_dev_reload again when idle cleans up the handoff file.
        let resp2 = prepare_dev_reload(State(state), None).await;
        assert_eq!(resp2.status(), StatusCode::OK);
        assert!(!handoff_path.exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
