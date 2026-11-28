use crate::db::Database;
use crate::llm;
use crate::models::*;
use crate::scheduler;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{delete, get, patch, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use std::fs;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/bots", get(list_bots).post(create_bot))
        .route("/api/bots/{id}", get(get_bot).patch(update_bot).delete(delete_bot))
        .route("/api/bots/{id}/messages", get(list_messages))
        .route("/api/bots/{id}/messages/stream", post(stream_message))
        .route("/api/bots/{id}/onboarding/stream", post(stream_onboarding))
        .route("/api/messages/{id}/reactions", post(toggle_reaction))
        .route("/api/messages/{id}/card-answer", post(answer_card))
        .route("/api/bots/{id}/attachments", post(upload_attachment))
        .route("/api/attachments/{filename}", get(serve_attachment))
        .route("/api/bots/{id}/library", get(get_library))
        .route("/api/bots/{id}/routines", get(list_routines).post(create_routine))
        .route("/api/routines/{id}", patch(update_routine).delete(delete_routine))
        .route("/api/routines/{id}/run", post(run_routine))
        .route("/api/bots/{id}/skills", get(list_skills).post(create_skill))
        .route("/api/skills/{id}", patch(update_skill).delete(delete_skill))
        .route("/api/connectors", get(list_global_connectors))
        .route("/api/connectors/{id}/toggle", post(toggle_connector))
        .route("/api/connectors/{id}", delete(delete_connector))
        .route("/api/bots/{id}/connectors", get(list_bot_connectors).post(add_bot_connector))
        .route("/api/vault", get(list_vault).post(create_vault))
        .route("/api/vault/{id}", delete(delete_vault))
        .route("/api/settings", get(get_settings).patch(patch_settings))
        .route("/api/settings/test-provider", post(test_provider))
        .route("/api/search", get(search))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok", "service": "clankers-backend" }))
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

async fn list_bots(State(state): State<AppState>) -> Response {
    match state.db.list_bots() {
        Ok(bots) => Json(bots).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_bot(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(b)) => Json(b).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_bot(State(state): State<AppState>, Json(req): Json<CreateBotReq>) -> Response {
    match state.db.create_bot(req) {
        Ok(bot) => (StatusCode::CREATED, Json(bot)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_bot(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotReq>,
) -> Response {
    match state.db.update_bot(&id, req) {
        Ok(Some(bot)) => Json(bot).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_bot(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_bot(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_messages(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.list_messages(&id) {
        Ok(msgs) => Json(msgs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn stream_onboarding(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let bot = state
        .db
        .get_bot(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Bot not found".into()))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(32);
    let db = state.db.clone();

    tokio::spawn(async move {
        let send_ev = |ev: StreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };

        let _ = tx.send(send_ev(StreamEvent::Thinking {})).await;
        tokio::time::sleep(Duration::from_millis(750)).await;

        let (greeting, card) = llm::build_onboarding_greeting(&bot.name, &settings.user_name);
        for word in greeting.split_inclusive(' ') {
            if tx
                .send(send_ev(StreamEvent::Delta {
                    text: word.to_string(),
                }))
                .await
                .is_err()
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(24)).await;
        }

        if let Ok(greeting_msg) = db.insert_message(&bot.id, "assistant", &greeting, None, vec![], None, false) {
            if let Ok(Some(updated_bot)) = db.get_bot(&bot.id) {
                let _ = tx
                    .send(send_ev(StreamEvent::Done {
                        message: greeting_msg,
                        bot: updated_bot,
                    }))
                    .await;
            }
        }

        tokio::time::sleep(Duration::from_millis(260)).await;
        if let Ok(card_msg) = db.insert_message(&bot.id, "assistant", "", None, vec![], Some(card), false) {
            if let Ok(Some(updated_bot)) = db.get_bot(&bot.id) {
                let _ = tx
                    .send(send_ev(StreamEvent::Card {
                        message: card_msg,
                        bot: updated_bot,
                    }))
                    .await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn stream_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendMessageReq>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let bot = state
        .db
        .get_bot(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Bot not found".into()))?;

    let _ = state.db.dismiss_open_cards(&id);
    let user_msg = state
        .db
        .insert_message(
            &id,
            "user",
            &req.content,
            req.reply_to_id,
            req.attachments,
            None,
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let history = state
        .db
        .list_messages(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let skills = state
        .db
        .list_skills(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let db = state.db.clone();

    tokio::spawn(async move {
        let send_ev = |ev: StreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };

        let _ = tx
            .send(send_ev(StreamEvent::UserMessage { message: user_msg }))
            .await;
        let _ = tx.send(send_ev(StreamEvent::Thinking {})).await;

        let mut llm_rx = llm::stream_reply(bot.clone(), history, skills, settings);
        let mut full_text = String::new();
        while let Some(chunk) = llm_rx.recv().await {
            match chunk {
                Ok(delta) => {
                    full_text.push_str(&delta);
                    if tx.send(send_ev(StreamEvent::Delta { text: delta })).await.is_err() {
                        return;
                    }
                }
                Err(err) => {
                    let _ = tx.send(send_ev(StreamEvent::Error { error: err })).await;
                    return;
                }
            }
        }

        let final_content = if full_text.trim().is_empty() {
            "Done.".to_string()
        } else {
            full_text
        };

        match db.insert_message(&bot.id, "assistant", &final_content, None, vec![], None, false) {
            Ok(assistant_msg) => {
                if let Ok(Some(updated_bot)) = db.get_bot(&bot.id) {
                    let _ = tx
                        .send(send_ev(StreamEvent::Done {
                            message: assistant_msg,
                            bot: updated_bot,
                        }))
                        .await;
                }
            }
            Err(e) => {
                let _ = tx.send(send_ev(StreamEvent::Error { error: e })).await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn toggle_reaction(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ToggleReactionReq>,
) -> Response {
    match state.db.toggle_reaction(&id, &req.emoji) {
        Ok(Some(msg)) => Json(msg).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn answer_card(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CardAnswerReq>,
) -> Response {
    match state.db.answer_card(&id, req.option_index) {
        Ok(Some((msg, label))) => Json(json!({ "message": msg, "label": label })).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Card message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn upload_attachment(
    State(state): State<AppState>,
    Path(_bot_id): Path<String>,
    Json(req): Json<UploadAttachmentReq>,
) -> Response {
    let bytes = match STANDARD.decode(req.base64.trim()) {
        Ok(b) => b,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, format!("Invalid base64: {e}")),
    };
    let ext = req
        .name
        .rsplit('.')
        .next()
        .filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_alphanumeric()))
        .unwrap_or("bin");
    let id = format!("att-{}", Uuid::new_v4());
    let filename = format!("{}.{}", id, ext);
    let path = state.db.attachments_dir.join(&filename);
    if let Err(e) = fs::write(&path, &bytes) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Write failed: {e}"));
    }
    let is_image = req.mime.starts_with("image/");
    let att = Attachment {
        id,
        filename: filename.clone(),
        original_name: req.name,
        mime: req.mime,
        size: bytes.len() as u64,
        url: format!("/api/attachments/{}", filename),
        is_image,
        source: req.source,
        created_at: Utc::now().to_rfc3339(),
    };
    (StatusCode::CREATED, Json(att)).into_response()
}

async fn serve_attachment(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Response {
    if filename.contains('/') || filename.contains("..") || filename.contains('\\') {
        return err_resp(StatusCode::BAD_REQUEST, "Invalid filename".into());
    }
    let path = state.db.attachments_dir.join(&filename);
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(_) => return err_resp(StatusCode::NOT_FOUND, "Attachment not found".into()),
    };
    let mime = match filename.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain; charset=utf-8",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, mime)], bytes).into_response()
}

async fn get_library(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.list_library(&id) {
        Ok(lib) => Json(lib).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_routines(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.list_routines(&id) {
        Ok(r) => Json(r).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_routine(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateRoutineReq>,
) -> Response {
    match state.db.create_routine(&id, req) {
        Ok(r) => (StatusCode::CREATED, Json(r)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_routine(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateRoutineReq>,
) -> Response {
    match state.db.update_routine(&id, req) {
        Ok(Some(r)) => Json(r).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Routine not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_routine(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_routine(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Routine not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn run_routine(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match scheduler::run_routine_now(&state.db, &id).await {
        Ok((message, bot)) => Json(json!({ "message": message, "bot": bot })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_skills(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.list_skills(&id) {
        Ok(s) => Json(s).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateSkillReq>,
) -> Response {
    match state.db.create_skill(&id, req) {
        Ok(s) => (StatusCode::CREATED, Json(s)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateSkillReq>,
) -> Response {
    match state.db.update_skill(&id, req) {
        Ok(Some(s)) => Json(s).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Skill not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_skill(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_skill(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Skill not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_global_connectors(State(state): State<AppState>) -> Response {
    match state.db.list_connectors(None) {
        Ok(c) => Json(c).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_bot_connectors(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.list_connectors(Some(&id)) {
        Ok(c) => Json(c).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn add_bot_connector(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddBotConnectorReq>,
) -> Response {
    match state.db.add_bot_connector(&id, req) {
        Ok(c) => (StatusCode::CREATED, Json(c)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn toggle_connector(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.toggle_connector(&id) {
        Ok(Some(c)) => Json(c).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Connector not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_connector(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_connector(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Connector not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct VaultQuery {
    bot_id: Option<String>,
}

async fn list_vault(State(state): State<AppState>, Query(q): Query<VaultQuery>) -> Response {
    match state.db.list_vault(q.bot_id.as_deref()) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_vault(State(state): State<AppState>, Json(req): Json<CreateVaultReq>) -> Response {
    match state.db.create_vault(req) {
        Ok(v) => (StatusCode::CREATED, Json(v)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_vault(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_vault(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Vault entry not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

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

async fn test_provider(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match llm::test_provider_connection(&settings).await {
        Ok(msg) => Json(json!({ "ok": true, "message": msg })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "ok": false, "message": e }))).into_response(),
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
}

async fn search(State(state): State<AppState>, Query(q): Query<SearchQuery>) -> Response {
    match state.db.search(q.q.as_deref().unwrap_or("")) {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}
