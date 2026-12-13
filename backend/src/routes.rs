use crate::db::Database;
use crate::integrations;
use crate::llm;
use crate::models::*;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, patch, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub active_streams: Arc<Mutex<HashMap<String, oneshot::Sender<()>>>>,
}

impl AppState {
    pub fn new(db: Database) -> Self {
        Self {
            db,
            active_streams: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/chats", get(list_chats).post(create_chat))
        .route(
            "/api/chats/{id}",
            get(get_chat).patch(update_chat).delete(delete_chat),
        )
        .route(
            "/api/chats/{id}/messages",
            get(list_messages).delete(clear_chat_messages),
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
        .route("/api/attachments", post(upload_attachment))
        .route(
            "/api/attachments/{filename}",
            get(serve_attachment).delete(delete_attachment),
        )
        .route("/api/projects", get(list_projects).post(create_project))
        .route(
            "/api/projects/{id}",
            get(get_project)
                .patch(update_project)
                .delete(delete_project),
        )
        .route("/api/settings", get(get_settings).patch(patch_settings))
        .route("/api/search", get(search))
        .route("/api/integrations/status", get(integrations_status))
        .route("/api/integrations/models", get(integrations_models))
        .route("/api/integrations/test", post(test_integration))
        .route("/api/integrations/antigravity/usage", get(antigravity_usage))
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

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "service": "clankers-backend" }))
}

// ============================================================================
// Chats
// ============================================================================

async fn list_chats(State(state): State<AppState>) -> Response {
    match state.db.list_chats() {
        Ok(chats) => Json(chats).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_chat(
    State(state): State<AppState>,
    Json(req): Json<CreateChatReq>,
) -> Response {
    match state.db.create_chat(req) {
        Ok(chat) => (StatusCode::CREATED, Json(chat)).into_response(),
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

async fn update_chat(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateChatReq>,
) -> Response {
    let project_changed = req.project_id.is_some();
    match state.db.update_chat(&id, req) {
        Ok(Some(chat)) => {
            if project_changed {
                let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
            }
            Json(chat).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_chat(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Some(cancel) = state.active_streams.lock().await.remove(&id) {
        let _ = cancel.send(());
    }
    let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
    match state.db.delete_chat(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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
    if let Some(cancel) = state.active_streams.lock().await.remove(&id) {
        let _ = cancel.send(());
    }
    let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
    match state.db.clear_chat_messages(&id) {
        Ok(()) => Json(json!({ "cleared": true })).into_response(),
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

async fn stop_chat_stream(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let stopped = if let Some(cancel) = state.active_streams.lock().await.remove(&id) {
        let _ = cancel.send(());
        true
    } else {
        false
    };
    Json(json!({ "stopped": stopped })).into_response()
}

async fn reset_chat_context(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_chat(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    let evicted = integrations::evict_acp_sessions_by_scope_prefix(&format!("chat:{id}")).await;
    Json(json!({ "reset": true, "evicted": evicted })).into_response()
}

fn spawn_sse_chat_stream(
    state: AppState,
    chat: Chat,
    initial_user_msg: Option<ChatMessage>,
    updated_chat: Option<Chat>,
    effective_model: String,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let (sse_tx, sse_rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        if let Some(ref umsg) = initial_user_msg {
            if let Ok(data) = serde_json::to_string(umsg) {
                let _ = sse_tx
                    .send(Ok(Event::default().event("user_message").data(data)))
                    .await;
            }
        }
        if let Some(ref c) = updated_chat {
            if let Ok(data) = serde_json::to_string(c) {
                let _ = sse_tx
                    .send(Ok(Event::default().event("chat_updated").data(data)))
                    .await;
            }
        }

        let history = match state.db.list_messages(&chat.id) {
            Ok(h) => h,
            Err(e) => {
                let _ = sse_tx
                    .send(Ok(Event::default()
                        .event("error")
                        .data(json!({ "error": e }).to_string())))
                    .await;
                return;
            }
        };

        let settings = state.db.get_settings().unwrap_or_default();
        let project = chat
            .project_id
            .as_deref()
            .and_then(|pid| state.db.get_project(pid).ok().flatten());

        let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
        {
            let mut map = state.active_streams.lock().await;
            if let Some(prev) = map.insert(chat.id.clone(), cancel_tx) {
                let _ = prev.send(());
            }
        }

        let mut llm_rx = llm::stream_chat_reply(
            chat.id.clone(),
            Some(effective_model.clone()),
            project,
            history,
            settings,
            state.db.attachments_dir.clone(),
        );

        let mut accumulated = String::new();
        let mut stream_err: Option<String> = None;

        loop {
            tokio::select! {
                _ = &mut cancel_rx => {
                    break;
                }
                chunk = llm_rx.recv() => {
                    match chunk {
                        Some(Ok(text)) => {
                            accumulated.push_str(&text);
                            let payload = json!({ "text": text }).to_string();
                            if sse_tx.send(Ok(Event::default().event("delta").data(payload))).await.is_err() {
                                break;
                            }
                        }
                        Some(Err(err)) => {
                            stream_err = Some(err);
                            break;
                        }
                        None => break,
                    }
                }
            }
        }

        {
            state.active_streams.lock().await.remove(&chat.id);
        }

        if let Some(err) = stream_err {
            if !accumulated.trim().is_empty() {
                let _ = state.db.create_message(
                    &chat.id,
                    "assistant",
                    &accumulated,
                    Some(&effective_model),
                    vec![],
                );
            }
            let _ = sse_tx
                .send(Ok(Event::default()
                    .event("error")
                    .data(json!({ "error": err }).to_string())))
                .await;
            return;
        }

        let final_content = accumulated.trim_end().to_string();
        if !final_content.is_empty() {
            match state.db.create_message(
                &chat.id,
                "assistant",
                &final_content,
                Some(&effective_model),
                vec![],
            ) {
                Ok(saved) => {
                    if let Ok(data) = serde_json::to_string(&saved) {
                        let _ = sse_tx
                            .send(Ok(Event::default().event("done").data(data)))
                            .await;
                    }
                }
                Err(e) => {
                    let _ = sse_tx
                        .send(Ok(Event::default()
                            .event("error")
                            .data(json!({ "error": e }).to_string())))
                        .await;
                }
            }
        } else {
            let _ = sse_tx
                .send(Ok(Event::default().event("done").data("null")))
                .await;
        }
    });

    Sse::new(ReceiverStream::new(sse_rx))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn stream_chat_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendChatMessageReq>,
) -> Response {
    if req.content.trim().is_empty() && req.attachments.is_empty() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Message content or attachment is required".into(),
        );
    }

    let mut chat = match state.db.get_chat(&id) {
        Ok(Some(c)) => c,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Chat not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let requested_model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let effective_model = requested_model
        .clone()
        .unwrap_or_else(|| chat.model.clone());

    let needs_title = chat.title.trim().is_empty() || chat.title == "New Chat";
    let needs_model_update = requested_model.as_deref().is_some_and(|m| m != chat.model);
    let mut updated_chat: Option<Chat> = None;

    if needs_title || needs_model_update {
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
                project_id: None,
                pinned: None,
            },
        ) {
            chat = c.clone();
            updated_chat = Some(c);
        }
    }

    let user_msg = match state.db.create_message(
        &chat.id,
        "user",
        &req.content,
        None,
        req.attachments,
    ) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    spawn_sse_chat_stream(state, chat, Some(user_msg), updated_chat, effective_model)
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

    spawn_sse_chat_stream(state, chat, None, updated_chat, effective_model).into_response()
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
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return err_resp(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "Attachment exceeds maximum allowed size of {} MB",
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            ),
        );
    }
    let ext = req
        .name
        .rsplit('.')
        .next()
        .filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin");
    let id = format!("att-{}", Uuid::new_v4());
    let filename = format!("{id}.{ext}");
    let path = state.db.attachments_dir.join(&filename);
    if let Err(e) = tokio::fs::write(&path, &bytes).await {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Write failed: {e}"));
    }
    let is_image = req.mime.starts_with("image/");
    let att = Attachment {
        id,
        filename: filename.clone(),
        original_name: req.name,
        mime: req.mime,
        size: bytes.len() as u64,
        url: format!("/api/attachments/{filename}"),
        is_image,
        created_at: Utc::now().to_rfc3339(),
    };
    (StatusCode::CREATED, Json(att)).into_response()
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
