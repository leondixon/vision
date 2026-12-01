use crate::artifacts;
use crate::computer;
use crate::db::Database;
use crate::integrations;
use crate::llm;
use crate::macos;
use crate::models::*;
use crate::orchestrator;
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
use std::collections::{HashSet, VecDeque};
use std::convert::Infallible;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;
const MAX_COMPUTER_FILE_BYTES: usize = 128 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub acp_swarm: crate::acp_swarm::AcpSwarmManager,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/bots", get(list_bots).post(create_bot))
        .route("/api/bots/{id}", get(get_bot).patch(update_bot).delete(delete_bot))
        .route("/api/teams", get(list_teams).post(create_team))
        .route("/api/teams/{id}", get(get_team).patch(update_team).delete(delete_team))
        .route("/api/projects", get(list_projects).post(create_project))
        .route("/api/projects/{id}", get(get_project).patch(update_project).delete(delete_project))
        .route("/api/bots/{id}/messages", get(list_messages).delete(clear_bot_messages))
        .route("/api/bots/{id}/messages/stream", post(stream_message))
        .route("/api/bots/{id}/messages/regenerate/stream", post(regenerate_message_stream))
        .route("/api/bots/{id}/onboarding/stream", post(stream_onboarding))
        .route("/api/bots/{id}/computer", get(get_bot_computer))
        .route("/api/bots/{id}/computer/file", get(get_bot_computer_file))
        .route("/api/bots/{id}/computer/status", post(set_bot_computer_status))
        .route("/api/bots/{id}/computer/exec", post(exec_bot_computer))
        .route("/api/bots/{id}/computer/logs/{log_id}/approve", post(approve_computer_log))
        .route("/api/bots/{id}/computer/logs/{log_id}/reject", post(reject_computer_log))
        .route("/api/bots/{id}/members", get(list_bot_members).post(create_bot_member))
        .route(
            "/api/bots/{id}/members/{member_id}",
            patch(update_bot_member).delete(delete_bot_member),
        )
        .route("/api/bots/{id}/teach", post(teach_task))
        .route("/api/macos/status", get(macos_status))
        .route("/api/macos/query", post(macos_query))
        .route("/api/events/updates", get(get_updates))
        .route("/api/messages/{id}", patch(update_message).delete(delete_message))
        .route("/api/messages/{id}/reactions", post(toggle_reaction))
        .route("/api/messages/{id}/card-answer", post(answer_card))
        .route("/api/bots/{id}/attachments", post(upload_attachment))
        .route(
            "/api/attachments/{filename}",
            get(serve_attachment).delete(delete_attachment),
        )
        .route("/api/bots/{id}/library", get(get_library))
        .route("/api/bots/{id}/routines", get(list_routines).post(create_routine))
        .route("/api/routines/{id}", patch(update_routine).delete(delete_routine))
        .route("/api/routines/{id}/run", post(run_routine))
        .route("/api/bots/{id}/skills", get(list_skills).post(create_skill))
        .route("/api/skills/{id}", patch(update_skill).delete(delete_skill))
        .route("/api/connectors", get(list_global_connectors))
        .route("/api/connectors/{id}/toggle", post(toggle_connector))
        .route("/api/connectors/{id}/credentials", patch(update_connector_credentials))
        .route("/api/connectors/{id}", delete(delete_connector))
        .route("/api/bots/{id}/connectors", get(list_bot_connectors).post(add_bot_connector))
        .route("/api/vault", get(list_vault).post(create_vault))
        .route("/api/vault/{id}", patch(update_vault).delete(delete_vault))
        .route("/api/settings", get(get_settings).patch(patch_settings))
        .route("/api/settings/test-provider", post(test_provider))
        .route("/api/integrations/status", get(integrations_status))
        .route("/api/integrations/models", get(integrations_models))
        .route("/api/integrations/test", post(test_integration))
        .route("/api/threads", get(list_threads).post(create_thread))
        .route("/api/threads/{id}", get(get_thread).patch(update_thread).delete(delete_thread))
        .route(
            "/api/threads/{id}/side-threads",
            get(list_side_threads).post(create_side_thread),
        )
        .route("/api/threads/{id}/post-decision", post(post_side_thread_decision))
        .route(
            "/api/threads/{id}/decisions",
            get(list_thread_decisions).post(create_thread_decision),
        )
        .route(
            "/api/threads/{id}/decisions/extract",
            post(extract_thread_decisions),
        )
        .route(
            "/api/decisions/{id}",
            patch(update_decision).delete(delete_decision),
        )
        .route("/api/decisions/{id}/sub-chat", post(open_decision_sub_chat))
        .route("/api/threads/{id}/participants", post(add_thread_participant))
        .route("/api/threads/{id}/participants/{bot_id}", delete(remove_thread_participant))
        .route("/api/threads/{id}/projects", post(add_thread_project))
        .route("/api/threads/{id}/projects/{project_id}", delete(remove_thread_project))
        .route("/api/threads/{id}/messages", get(list_thread_messages))
        .route("/api/threads/{id}/messages/stream", post(stream_thread_message))
        .route(
            "/api/threads/{id}/messages/regenerate/stream",
            post(regenerate_thread_message_stream),
        )
        .route("/api/threads/{id}/acp/permission", post(respond_acp_permission))
        .route("/api/threads/{id}/acp/cancel", post(cancel_acp_turn))
        .route("/api/threads/{id}/attachments", post(upload_thread_attachment))
        .route("/api/threads/{id}/summarize", post(summarize_thread))
        .route(
            "/api/thread-messages/{id}",
            patch(update_thread_message).delete(delete_thread_message),
        )
        .route("/api/thread-messages/{id}/reactions", post(toggle_thread_reaction))
        .route("/api/search", get(search))
        .route("/api/artifacts", get(list_artifacts_route).post(create_artifact_route))
        .route(
            "/api/artifacts/{id}",
            get(get_artifact_route)
                .patch(update_artifact_route)
                .delete(delete_artifact_route),
        )
        .route("/api/workspace/files", get(list_workspace_files_route))
        .route("/preview/{token}", get(serve_preview_root))
        .route("/preview/{token}/", get(serve_preview_dir_index))
        .route("/preview/{token}/{*path}", get(serve_preview_subpath))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok", "service": "clankers-backend" }))
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

#[derive(Deserialize)]
struct ListBotsQuery {
    #[serde(default)]
    include_hidden: bool,
}

async fn list_bots(
    State(state): State<AppState>,
    Query(q): Query<ListBotsQuery>,
) -> Response {
    match state.db.list_bots_with_hidden(q.include_hidden) {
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

async fn list_teams(State(state): State<AppState>) -> Response {
    match state.db.list_teams() {
        Ok(teams) => Json(teams).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_team(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_team(&id) {
        Ok(Some(team)) => Json(team).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Team not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_team(State(state): State<AppState>, Json(req): Json<CreateTeamReq>) -> Response {
    match state.db.create_team(req) {
        Ok(team) => (StatusCode::CREATED, Json(team)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_team(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateTeamReq>,
) -> Response {
    match state.db.update_team(&id, req) {
        Ok(Some(team)) => Json(team).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Team not found".into()),
        Err(e) => {
            let status = if e.contains("cannot be empty") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            err_resp(status, e)
        }
    }
}

async fn delete_team(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_team(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Team not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_projects(State(state): State<AppState>) -> Response {
    match state.db.list_projects() {
        Ok(projects) => Json(projects).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_project(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_project(&id) {
        Ok(Some(project)) => Json(project).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_project(
    State(state): State<AppState>,
    Json(req): Json<CreateProjectReq>,
) -> Response {
    match state.db.create_project(req) {
        Ok(project) => (StatusCode::CREATED, Json(project)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateProjectReq>,
) -> Response {
    match state.db.update_project(&id, req) {
        Ok(Some(project)) => Json(project).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_project(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_project(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn add_thread_project(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddThreadProjectReq>,
) -> Response {
    match state.db.add_thread_project(&id, &req.project_id) {
        Ok(Some((project, thread))) => Json(json!({
            "project": project,
            "thread": thread
        }))
        .into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn remove_thread_project(
    State(state): State<AppState>,
    Path((id, project_id)): Path<(String, String)>,
) -> Response {
    match state.db.remove_thread_project(&id, &project_id) {
        Ok(Some(thread)) => Json(json!({ "thread": thread })).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize, Default)]
struct PaginationQuery {
    limit: Option<usize>,
    offset: Option<usize>,
}

async fn list_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<PaginationQuery>,
) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_messages_paginated(&id, q.limit, q.offset) {
        Ok(msgs) => Json(msgs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn clear_bot_messages(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.clear_bot_messages(&id) {
        Ok(deleted) => Json(json!({ "deleted": deleted })).into_response(),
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

        let (greeting, card) = llm::build_onboarding_greeting(&bot, &settings.user_name);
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

fn spawn_kickoff_specialist_replies(
    db: Database,
    thread: Thread,
    all_bots: Vec<Bot>,
    mentioned_ids: Vec<String>,
    settings: AppSettings,
) {
    if mentioned_ids.is_empty() {
        return;
    }
    tokio::spawn(async move {
        let mut current_thread = thread;
        let targets: Vec<Bot> = mentioned_ids
            .iter()
            .filter_map(|id| all_bots.iter().find(|b| b.id == *id).cloned())
            .filter(|b| b.role != "chief_of_staff")
            .collect();
        for responder in targets {
            let history = db
                .list_thread_messages(&current_thread.id)
                .unwrap_or_default();
            let skills = db.list_skills(&responder.id).unwrap_or_default();
            let ws_ctx = build_bot_workspace_context(&db, &responder);
            let mut llm_rx = llm::stream_thread_reply(
                responder.clone(),
                current_thread.clone(),
                history,
                skills,
                settings.clone(),
                ws_ctx,
                Some(db.clone()),
                None,
            );
            let mut full_text = String::new();
            let mut had_error = false;
            while let Some(chunk) = llm_rx.recv().await {
                match chunk {
                    Ok(delta) => full_text.push_str(&delta),
                    Err(err) => {
                        eprintln!(
                            "[kickoff] Specialist '{}' failed in thread {}: {}",
                            responder.name, current_thread.id, err
                        );
                        had_error = true;
                        break;
                    }
                }
            }
            if had_error || full_text.trim().is_empty() {
                continue;
            }
            let (reply_mentions, _) = orchestrator::extract_mentions(&full_text, &all_bots);
            if let Ok(_) = db.insert_thread_message(
                &current_thread.id,
                "bot",
                Some(responder.id.clone()),
                &responder.name,
                Some(responder.shape.clone()),
                Some(responder.color.clone()),
                responder.provider.clone(),
                &full_text,
                None,
                reply_mentions,
                vec![],
                None,
                true,
            ) {
                current_thread = db
                    .get_thread(&current_thread.id)
                    .ok()
                    .flatten()
                    .unwrap_or(current_thread);
            }
        }
    });
}

async fn apply_chief_thread_plan(
    db: &Database,
    bot: &Bot,
    origin_msg_id: Option<String>,
    full_text: &str,
    workspace_bots: &[Bot],
    settings: &AppSettings,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) -> (String, Option<ThreadRef>) {
    let send_ev = |ev: StreamEvent| -> Result<Event, Infallible> {
        Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
    };
    let mut thread_ref: Option<ThreadRef> = None;
    let (cleaned, plan_opt) = orchestrator::parse_thread_plan(full_text);
    if let Some(plan) = plan_opt {
        let mut participant_ids: Vec<String> = Vec::new();
        for token in &plan.participants {
            if let Some(bid) = orchestrator::resolve_bot_identifier(token, workspace_bots) {
                if bid != bot.id && !participant_ids.contains(&bid) {
                    participant_ids.push(bid);
                }
            }
        }
        let create_req = CreateThreadReq {
            title: plan.title.clone(),
            slug: plan.slug.clone(),
            topic: Some(plan.topic.clone()),
            participant_ids: participant_ids.clone(),
            team_ids: Vec::new(),
            project_ids: Vec::new(),
            created_by_bot_id: Some(bot.id.clone()),
            origin_message_id: origin_msg_id,
            initial_message: None,
            parent_thread_id: None,
            parent_message_id: None,
            execution_mode: None,
            acp_working_dir: None,
        };
        if let Ok(created_thread) = db.create_thread(create_req) {
            let sys_text = if created_thread.topic.is_empty() {
                format!("{} started #{}", bot.name, created_thread.slug)
            } else {
                format!(
                    "{} started #{} — {}",
                    bot.name, created_thread.slug, created_thread.topic
                )
            };
            let _ = db.insert_thread_message(
                &created_thread.id,
                "system",
                None,
                "System",
                None,
                None,
                None,
                &sys_text,
                None,
                vec![],
                vec![],
                None,
                false,
            );

            let kickoff = if plan.kickoff.trim().is_empty() {
                format!(
                    "Kicking off **#{}** — {}",
                    created_thread.slug, created_thread.topic
                )
            } else {
                plan.kickoff.trim().to_string()
            };
            let (kickoff_mentions, _) = orchestrator::extract_mentions(&kickoff, workspace_bots);
            let _ = db.insert_thread_message(
                &created_thread.id,
                "bot",
                Some(bot.id.clone()),
                &bot.name,
                Some(bot.shape.clone()),
                Some(bot.color.clone()),
                bot.provider.clone(),
                &kickoff,
                None,
                kickoff_mentions.clone(),
                vec![],
                None,
                false,
            );

            let refreshed = db
                .get_thread(&created_thread.id)
                .ok()
                .flatten()
                .unwrap_or(created_thread);

            let tref = ThreadRef {
                thread_id: refreshed.id.clone(),
                slug: refreshed.slug.clone(),
                title: refreshed.title.clone(),
                topic: refreshed.topic.clone(),
                participant_ids: refreshed
                    .participants
                    .iter()
                    .map(|p| p.bot_id.clone())
                    .collect(),
            };
            thread_ref = Some(tref);

            // Auto-trigger replies from mentioned specialists (or planned participants if none explicitly mentioned)
            let trigger_ids = if kickoff_mentions.is_empty() {
                participant_ids
            } else {
                kickoff_mentions
            };
            spawn_kickoff_specialist_replies(
                db.clone(),
                refreshed.clone(),
                workspace_bots.to_vec(),
                trigger_ids,
                settings.clone(),
            );

            let _ = tx
                .send(send_ev(StreamEvent::ThreadCreated { thread: refreshed }))
                .await;
        }
    }
    let final_content = if cleaned.trim().is_empty() {
        if let Some(ref tref) = thread_ref {
            format!("Spun up **#{}** ({}) for this.", tref.slug, tref.title)
        } else {
            "Done.".to_string()
        }
    } else {
        cleaned
    };
    (final_content, thread_ref)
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

    let is_chief = bot.role == "chief_of_staff";
    let workspace_ctx = build_bot_workspace_context(&state.db, &bot);
    let (extra_ctx, workspace_bots) = if is_chief {
        let bots = state.db.list_bots().unwrap_or_default();
        let threads = state.db.list_threads().unwrap_or_default();
        let chief_ctx = orchestrator::build_chief_of_staff_context(&bots, &threads);
        let combined = match workspace_ctx {
            Some(ws) => format!("{chief_ctx}\n\n{ws}"),
            None => chief_ctx,
        };
        (Some(combined), bots)
    } else {
        (workspace_ctx, Vec::new())
    };

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let db = state.db.clone();
    let origin_msg_id = user_msg.id.clone();

    tokio::spawn(async move {
        let send_ev = |ev: StreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };

        let _ = tx
            .send(send_ev(StreamEvent::UserMessage { message: user_msg }))
            .await;
        let _ = tx.send(send_ev(StreamEvent::Thinking {})).await;

        let (art_tx, mut art_rx) = mpsc::channel::<(Artifact, bool)>(16);
        let art_hook = llm::ArtifactToolHook::new("bot", Some(bot.id.clone()), Some(art_tx));
        let mut llm_rx = llm::stream_reply_with_context(
            bot.clone(),
            history,
            skills,
            settings.clone(),
            extra_ctx,
            workspace_bots.clone(),
            Some(db.clone()),
            Some(art_hook.clone()),
        );
        let mut full_text = String::new();
        let mut plan_filter = orchestrator::ThreadPlanStreamFilter::new();
        let mut art_filter = artifacts::ArtifactBlockStreamFilter::new();
        loop {
            tokio::select! {
                biased;
                Some((art, auto_open)) = art_rx.recv() => {
                    let _ = tx
                        .send(send_ev(StreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }))
                        .await;
                }
                chunk = llm_rx.recv() => {
                    let Some(chunk) = chunk else { break; };
                    match chunk {
                        Ok(delta) => {
                            full_text.push_str(&delta);
                            let after_plan = if is_chief {
                                plan_filter.push(&delta)
                            } else {
                                delta
                            };
                            let visible = art_filter.push(&after_plan);
                            if !visible.is_empty()
                                && tx
                                    .send(send_ev(StreamEvent::Delta { text: visible }))
                                    .await
                                    .is_err()
                            {
                                return;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(send_ev(StreamEvent::Error { error: err })).await;
                            return;
                        }
                    }
                }
            }
        }
        while let Ok((art, auto_open)) = art_rx.try_recv() {
            let _ = tx
                .send(send_ev(StreamEvent::ArtifactCreated {
                    artifact: art,
                    auto_open,
                }))
                .await;
        }
        let mut tail = String::new();
        if is_chief {
            let plan_tail = plan_filter.finish();
            if !plan_tail.is_empty() {
                tail.push_str(&art_filter.push(&plan_tail));
            }
        }
        tail.push_str(&art_filter.finish());
        if !tail.is_empty() {
            let _ = tx.send(send_ev(StreamEvent::Delta { text: tail })).await;
        }

        let (raw_final_content, thread_ref) = if is_chief {
            apply_chief_thread_plan(
                &db,
                &bot,
                Some(origin_msg_id),
                &full_text,
                &workspace_bots,
                &settings,
                &tx,
            )
            .await
        } else if full_text.trim().is_empty() {
            ("Done.".to_string(), None)
        } else {
            (full_text, None)
        };

        let (cleaned_content, artifact_blocks) = artifacts::parse_artifact_blocks(&raw_final_content);
        let final_content = if cleaned_content.trim().is_empty() {
            if !artifact_blocks.is_empty() {
                "Opened in Viewer.".to_string()
            } else {
                "Done.".to_string()
            }
        } else {
            cleaned_content
        };

        match db.insert_message_with_thread_ref(
            &bot.id,
            "assistant",
            &final_content,
            None,
            vec![],
            None,
            thread_ref,
            true,
        ) {
            Ok(mut assistant_msg) => {
                let tool_art_ids = art_hook.take_created_ids();
                let mut attached = db
                    .attach_artifacts_to_message(&tool_art_ids, &assistant_msg.id)
                    .unwrap_or_default();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &db,
                        "bot",
                        Some(&bot.id),
                        Some(&assistant_msg.id),
                        Some(&bot.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        attached.push(art.clone());
                        let _ = tx
                            .send(send_ev(StreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            }))
                            .await;
                    }
                }
                assistant_msg.artifacts = attached;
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

fn save_attachment_bytes(state: &AppState, req: UploadAttachmentReq) -> Response {
    let bytes = match STANDARD.decode(req.base64.trim()) {
        Ok(b) => b,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, format!("Invalid base64: {e}")),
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

async fn upload_attachment(
    State(state): State<AppState>,
    Path(bot_id): Path<String>,
    Json(req): Json<UploadAttachmentReq>,
) -> Response {
    match state.db.get_bot(&bot_id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    save_attachment_bytes(&state, req)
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
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(_) => return err_resp(StatusCode::NOT_FOUND, "Attachment not found".into()),
    };
    let ext = safe_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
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
        if let Ok(val) = format!("attachment; filename=\"{}\"", safe_name).parse() {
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
    if !path.exists() {
        return err_resp(StatusCode::NOT_FOUND, "Attachment not found".into());
    }
    match fs::remove_file(&path) {
        Ok(()) => Json(json!({ "deleted": true })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, format!("Delete failed: {e}")),
    }
}

async fn get_library(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_library(&id) {
        Ok(lib) => Json(lib).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_routines(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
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

async fn update_connector_credentials(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchConnectorCredentialsReq>,
) -> Response {
    match state
        .db
        .update_connector_credentials(&id, req.token, req.config_json)
    {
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

async fn update_vault(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchVaultReq>,
) -> Response {
    match state.db.update_vault(&id, req) {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Vault entry not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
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

// ============================================================================
// Integrations Endpoints
// ============================================================================

#[derive(Deserialize, Default)]
struct IntegrationModelsQuery {
    #[serde(default)]
    refresh: bool,
}

async fn integrations_status(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let status = integrations::check_all_integrations(&settings).await;
    Json(status).into_response()
}

async fn integrations_models(
    State(state): State<AppState>,
    Query(q): Query<IntegrationModelsQuery>,
) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let res = integrations::fetch_all_integration_models(&settings, q.refresh).await;
    Json(res).into_response()
}

async fn test_integration(
    State(state): State<AppState>,
    Json(req): Json<TestIntegrationReq>,
) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match integrations::test_integration(&settings, &req.integration).await {
        Ok(check) => Json(json!({
            "ok": check.available,
            "message": check.detail,
            "check": check
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

// ============================================================================
// Threads Endpoints
// ============================================================================

#[derive(Deserialize, Default)]
struct ListThreadsQuery {
    #[serde(default)]
    include_side_threads: bool,
}

async fn list_threads(
    State(state): State<AppState>,
    Query(q): Query<ListThreadsQuery>,
) -> Response {
    match state.db.list_threads_filtered(q.include_side_threads) {
        Ok(threads) => Json(threads).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_side_threads(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_thread(&id) {
        Ok(Some(_)) => match state.db.list_side_threads(&id) {
            Ok(threads) => Json(threads).into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_side_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<CreateSideThreadReq>>,
) -> Response {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    match state.db.create_or_get_side_thread(&id, req) {
        Ok((thread, created)) => {
            let status = if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, Json(thread)).into_response()
        }
        Err(e) => {
            let status = if e.to_lowercase().contains("not found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            err_resp(status, e)
        }
    }
}

async fn post_side_thread_decision(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<PostDecisionReq>>,
) -> Response {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    let side = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some(parent_id) = side.parent_thread_id.clone() else {
        return err_resp(StatusCode::BAD_REQUEST, "Thread is not a side thread".into());
    };

    match state.db.get_thread(&parent_id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Parent thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }

    let decision = if !req.content.trim().is_empty() {
        req.content.trim().to_string()
    } else {
        let msgs = match state.db.list_thread_messages(&id) {
            Ok(m) => m,
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        match msgs
            .iter()
            .rev()
            .find(|m| m.sender_type != "system" && !m.content.trim().is_empty())
        {
            Some(m) => m.content.trim().to_string(),
            None => {
                return err_resp(
                    StatusCode::BAD_REQUEST,
                    "No decision content or messages in side thread".into(),
                )
            }
        }
    };

    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let formatted = format!(
        "**Decision from side thread \"{}\"**\n\n{}",
        side.title, decision
    );
    let metadata = json!({
        "kind": "side_thread_decision",
        "side_thread_id": side.id,
        "side_thread_title": side.title,
    });

    let posted_msg = match state.db.insert_thread_message(
        &parent_id,
        "user",
        None,
        &settings.user_name,
        None,
        None,
        None,
        &formatted,
        side.parent_message_id.clone(),
        vec![],
        vec![],
        Some(metadata),
        false,
    ) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let updated_parent = match state.db.get_thread(&parent_id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Parent thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    Json(json!({
        "message": posted_msg,
        "parent_thread": updated_parent,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct ListDecisionsQuery {
    #[serde(default)]
    side_thread_id: Option<String>,
}

async fn list_thread_decisions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ListDecisionsQuery>,
) -> Response {
    match state.db.get_thread(&id) {
        Ok(Some(_)) => match state
            .db
            .list_thread_decisions(&id, q.side_thread_id.as_deref())
        {
            Ok(decisions) => Json(decisions).into_response(),
            Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_thread_decision(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateDecisionReq>,
) -> Response {
    match state.db.create_decision(&id, req) {
        Ok(decision) => (StatusCode::CREATED, Json(decision)).into_response(),
        Err(e) => {
            let status = if e.to_lowercase().contains("not found") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            err_resp(status, e)
        }
    }
}

async fn extract_thread_decisions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ExtractDecisionsReq>>,
) -> Response {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let side_opt = req
        .side_thread_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if thread.parent_thread_id.is_some() && thread.decision_id.is_none() {
                Some(thread.id.clone())
            } else {
                None
            }
        });

    if let Some(ref mid) = req.message_id {
        let msg = match state.db.get_thread_message(mid) {
            Ok(Some(m)) => m,
            Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread message not found".into()),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        if let Err(e) = state.db.ensure_decisions_for_message(
            &id,
            &msg.id,
            &msg.content,
            side_opt.as_deref(),
        ) {
            return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    } else {
        let scan_thread_id = side_opt.as_deref().unwrap_or(&id);
        let msgs = match state.db.list_thread_messages(scan_thread_id) {
            Ok(m) => m,
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        for m in msgs
            .iter()
            .filter(|m| m.sender_type != "system" && !m.content.trim().is_empty())
        {
            let _ = state.db.ensure_decisions_for_message(
                &id,
                &m.id,
                &m.content,
                side_opt.as_deref(),
            );
        }
    }

    match state.db.list_thread_decisions(&id, side_opt.as_deref()) {
        Ok(decisions) => Json(decisions).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_decision(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateDecisionReq>,
) -> Response {
    let prev = match state.db.get_decision(&id) {
        Ok(Some(d)) => d,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Decision not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let post_to_main = req.post_to_main.unwrap_or(true);
    let updated = match state.db.update_decision(&id, req) {
        Ok(Some(d)) => d,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Decision not found".into()),
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };

    let mut main_message: Option<ThreadMessage> = None;
    if prev.status != "resolved" && updated.status == "resolved" && post_to_main {
        let settings = state.db.get_settings().unwrap_or_default();
        let content = if !updated.resolution.trim().is_empty() {
            format!(
                "**Decision resolved: {}**\n\n{}",
                updated.title,
                updated.resolution.trim()
            )
        } else {
            format!("**Decision resolved: {}**", updated.title)
        };
        let metadata = json!({
            "kind": "decision_resolved",
            "decision_id": updated.id,
            "decision_title": updated.title,
            "resolution": updated.resolution,
            "sub_thread_id": updated.sub_thread_id,
            "side_thread_id": updated.side_thread_id,
        });
        if let Ok(msg) = state.db.insert_thread_message(
            &updated.thread_id,
            "user",
            None,
            &settings.user_name,
            None,
            None,
            None,
            &content,
            updated.source_message_id.clone(),
            vec![],
            vec![],
            Some(metadata),
            false,
        ) {
            main_message = Some(msg);
        }
    }

    let parent_thread = state.db.get_thread(&updated.thread_id).ok().flatten();
    Json(json!({
        "decision": updated,
        "main_message": main_message,
        "parent_thread": parent_thread,
    }))
    .into_response()
}

async fn delete_decision(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_decision(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Decision not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn open_decision_sub_chat(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.open_decision_sub_chat(&id) {
        Ok(Some((decision, thread, messages))) => Json(json!({
            "decision": decision,
            "thread": thread,
            "messages": messages,
        }))
        .into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Decision not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_thread(
    State(state): State<AppState>,
    Json(req): Json<CreateThreadReq>,
) -> Response {
    match state.db.create_thread(req) {
        Ok(thread) => (StatusCode::CREATED, Json(thread)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_thread(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_thread(&id) {
        Ok(Some(t)) => Json(t).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateThreadReq>,
) -> Response {
    match state.db.update_thread(&id, req) {
        Ok(Some(t)) => Json(t).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_thread(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_thread(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn add_thread_participant(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddParticipantReq>,
) -> Response {
    match state.db.add_thread_participant(&id, &req.bot_id, req.is_lead) {
        Ok(Some((participant, thread))) => {
            let sys_msg = match state.db.insert_thread_message(
                &id,
                "system",
                None,
                "System",
                None,
                None,
                None,
                &format!("{} joined the thread.", participant.name),
                None,
                vec![],
                vec![],
                None,
                false,
            ) {
                Ok(m) => m,
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let updated_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(thread);
            Json(json!({
                "participant": participant,
                "thread": updated_thread,
                "system_message": sys_msg
            }))
            .into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn remove_thread_participant(
    State(state): State<AppState>,
    Path((id, bot_id)): Path<(String, String)>,
) -> Response {
    let bot_name = state
        .db
        .get_bot(&bot_id)
        .ok()
        .flatten()
        .map(|b| b.name)
        .unwrap_or_else(|| "Bot".to_string());
    match state.db.remove_thread_participant(&id, &bot_id) {
        Ok(Some(thread)) => {
            let sys_msg = match state.db.insert_thread_message(
                &id,
                "system",
                None,
                "System",
                None,
                None,
                None,
                &format!("{} left the thread.", bot_name),
                None,
                vec![],
                vec![],
                None,
                false,
            ) {
                Ok(m) => m,
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            let updated_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(thread);
            Json(json!({
                "thread": updated_thread,
                "system_message": sys_msg
            }))
            .into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_thread_messages(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<PaginationQuery>,
) -> Response {
    match state.db.get_thread(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_thread_messages_paginated(&id, q.limit, q.offset) {
        Ok(msgs) => Json(msgs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_thread_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchMessageReq>,
) -> Response {
    match state.db.update_thread_message(&id, &req.content) {
        Ok(Some(msg)) => Json(msg).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_thread_message(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.delete_thread_message(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Thread message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn upload_thread_attachment(
    State(state): State<AppState>,
    Path(thread_id): Path<String>,
    Json(req): Json<UploadAttachmentReq>,
) -> Response {
    match state.db.get_thread(&thread_id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    save_attachment_bytes(&state, req)
}

async fn toggle_thread_reaction(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ToggleReactionReq>,
) -> Response {
    match state.db.toggle_thread_reaction(&id, &req.emoji) {
        Ok(Some(msg)) => Json(msg).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread message not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn summarize_thread(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let msgs = match state.db.list_thread_messages(&id) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = state.db.get_settings().unwrap_or_default();

    let participant_names: Vec<String> = thread.participants.iter().map(|p| p.name.clone()).collect();
    let fallback_summary = || {
        let highlights: Vec<String> = msgs
            .iter()
            .filter(|m| m.sender_type != "system" && !m.content.trim().is_empty())
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| {
                let line = m.content.lines().next().unwrap_or("").trim();
                let clipped: String = line.chars().take(120).collect();
                format!("- **{}**: {}", m.sender_name, clipped)
            })
            .collect();

        format!(
            "**Summary of #{} ({})**\nParticipants: {}\nMessages: {}\n\n{}",
            thread.slug,
            thread.title,
            participant_names.join(", "),
            msgs.len(),
            if highlights.is_empty() {
                "No messages yet.".to_string()
            } else {
                highlights.join("\n")
            }
        )
    };

    let summary = if settings.provider != "local_smart" && !msgs.is_empty() {
        let transcript: String = msgs
            .iter()
            .filter(|m| !m.content.trim().is_empty())
            .rev()
            .take(40)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| format!("[{}]: {}", m.sender_name, m.content.trim()))
            .collect::<Vec<_>>()
            .join("\n\n");

        let summarizer_bot = Bot {
            id: "bot-summarizer".into(),
            name: "Thread Summarizer".into(),
            shape: "star".into(),
            color: "#1884fc".into(),
            description: "Concise thread summarizer".into(),
            system_prompt: "Summarize the following multi-bot thread concisely in Markdown with key decisions, findings, and open next steps.".into(),
            is_private: true,
            pinned: false,
            section: None,
            hidden: true,
            unread_count: 0,
            voice: String::new(),
            voice_speed: String::new(),
            language: "Auto-detect".into(),
            computer_status: "asleep".into(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            role: "specialist".into(),
            provider: None,
            model: None,
            working_dir: None,
            claude_model: None,
            antigravity_model: None,
            pi_model: None,
        };
        let prompt_msg = Message {
            id: "summarize-req".into(),
            bot_id: summarizer_bot.id.clone(),
            role: "user".into(),
            content: format!(
                "Summarize thread #{} ({})\nTopic: {}\nParticipants: {}\n\nTranscript:\n{}",
                thread.slug,
                thread.title,
                thread.topic,
                participant_names.join(", "),
                transcript
            ),
            reply_to_id: None,
            attachments: vec![],
            card: None,
            reactions: vec![],
            request_id: "summarize".into(),
            created_at: Utc::now().to_rfc3339(),
            thread_ref: None,
            artifacts: vec![],
        };
        match llm::generate_complete_reply_with_context(
            summarizer_bot,
            vec![prompt_msg],
            vec![],
            settings,
            None,
            vec![],
            None,
        )
        .await
        {
            Ok(text) if !text.trim().is_empty() => text.trim().to_string(),
            _ => fallback_summary(),
        }
    } else {
        fallback_summary()
    };

    let sys_msg = match state.db.insert_thread_message(
        &id,
        "system",
        None,
        "Summary",
        None,
        None,
        None,
        &summary,
        None,
        vec![],
        vec![],
        Some(json!({ "kind": "summary" })),
        false,
    ) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let updated_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(thread);
    Json(json!({
        "summary": summary,
        "message": sys_msg,
        "thread": updated_thread
    }))
    .into_response()
}

fn working_bot_from_bot(bot: &Bot, activity: Option<String>) -> WorkingBot {
    WorkingBot {
        id: bot.id.clone(),
        bot_id: Some(bot.id.clone()),
        name: bot.name.clone(),
        shape: bot.shape.clone(),
        color: bot.color.clone(),
        provider: bot.provider.clone(),
        status: "working".to_string(),
        activity,
    }
}

async fn stream_thread_message(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SendThreadMessageReq>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let initial_thread = state
        .db
        .get_thread(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Thread not found".into()))?;

    let all_bots = state
        .db
        .list_bots()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (mentioned_bot_ids, mention_all) = orchestrator::extract_mentions(&req.content, &all_bots);

    let user_msg = state
        .db
        .insert_thread_message(
            &id,
            "user",
            None,
            &settings.user_name,
            None,
            None,
            None,
            &req.content,
            req.reply_to_id.clone(),
            mentioned_bot_ids.clone(),
            req.attachments.clone(),
            None,
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    let db = state.db.clone();
    let acp_swarm_mgr = state.acp_swarm.clone();

    tokio::spawn(async move {
        let send_ev = |ev: ThreadStreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };

        let user_msg_id = user_msg.id.clone();
        let _ = tx
            .send(send_ev(ThreadStreamEvent::UserMessage { message: user_msg }))
            .await;

        let mut thread = db.get_thread(&id).ok().flatten().unwrap_or(initial_thread);

        if settings.agent_engine == "antigravity"
            && thread.execution_mode == "acp_swarm"
            && thread.parent_thread_id.is_none()
            && thread.decision_id.is_none()
        {
            crate::acp_swarm::handle_thread_turn(
                db.clone(),
                acp_swarm_mgr.clone(),
                thread,
                all_bots,
                settings,
                req.content.clone(),
                tx.clone(),
            )
            .await;
            return;
        }

        // Auto-invite any @mentioned (or explicit target) non-participant workspace bots
        let mut invite_ids = mentioned_bot_ids.clone();
        for tid in &req.target_bot_ids {
            if !invite_ids.contains(tid) {
                invite_ids.push(tid.clone());
            }
        }
        for bot_id in invite_ids {
            let already_in = thread.participants.iter().any(|p| p.bot_id == bot_id);
            if !already_in {
                if let Ok(Some((participant, updated_thread))) =
                    db.add_thread_participant(&thread.id, &bot_id, false)
                {
                    thread = updated_thread;
                    let _ = tx
                        .send(send_ev(ThreadStreamEvent::ParticipantAdded {
                            participant: participant.clone(),
                            thread: thread.clone(),
                        }))
                        .await;
                    if let Ok(sys_msg) = db.insert_thread_message(
                        &thread.id,
                        "system",
                        None,
                        "System",
                        None,
                        None,
                        None,
                        &format!("{} joined the thread.", participant.name),
                        None,
                        vec![],
                        vec![],
                        None,
                        false,
                    ) {
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::SystemMessage { message: sys_msg }))
                            .await;
                    }
                }
            }
        }

        // Select initial responders
        let responders = orchestrator::select_thread_responders(
            &thread,
            &all_bots,
            &mentioned_bot_ids,
            mention_all,
            &req.target_bot_ids,
            &[],
        );

        struct HandoffTask {
            from_bot: Bot,
            source_message_id: String,
            to_bot_id: String,
            task_summary: String,
            hop: u8,
        }

        const MAX_HANDOFF_HOPS: u8 = 2;

        let mut replied_bot_ids: Vec<String> = Vec::new();
        let mut queued_bot_ids: HashSet<String> = HashSet::new();
        let mut handoff_queue: VecDeque<HandoffTask> = VecDeque::new();

        let root_thread_id = thread
            .parent_thread_id
            .clone()
            .unwrap_or_else(|| thread.id.clone());
        let current_side_thread_id = if thread.parent_thread_id.is_some() && thread.decision_id.is_none() {
            Some(thread.id.clone())
        } else {
            None
        };

        let enqueue_handoffs = |from_bot: &Bot,
                                source_message_id: &str,
                                final_content: &str,
                                reply_mentions: &[String],
                                current_hop: u8,
                                current_thread: &Thread,
                                replied_ids: &[String],
                                queued_ids: &mut HashSet<String>,
                                queue: &mut VecDeque<HandoffTask>| {
            if current_hop >= MAX_HANDOFF_HOPS {
                return;
            }
            for mid in reply_mentions {
                if mid == &from_bot.id {
                    continue;
                }
                let is_participant = current_thread.participants.iter().any(|p| p.bot_id == *mid);
                if !is_participant {
                    continue;
                }
                if replied_ids.contains(mid) || queued_ids.contains(mid) {
                    continue;
                }
                let Some(to_bot) = all_bots.iter().find(|b| b.id == *mid) else {
                    continue;
                };
                // Never re-trigger Chief of Staff in a handoff loop
                if to_bot.role == "chief_of_staff" {
                    continue;
                }
                let task_summary =
                    orchestrator::extract_handoff_summary(final_content, &to_bot.name);
                queued_ids.insert(mid.clone());
                queue.push_back(HandoffTask {
                    from_bot: from_bot.clone(),
                    source_message_id: source_message_id.to_string(),
                    to_bot_id: mid.clone(),
                    task_summary,
                    hop: current_hop + 1,
                });
            }
        };

        let is_main_thread = thread.parent_thread_id.is_none() && thread.decision_id.is_none();
        let mut turn_transcript: Vec<ThreadMessage> = Vec::new();

        for responder in responders {
            let _ = tx
                .send(send_ev(ThreadStreamEvent::BotThinking {
                    bot_id: responder.id.clone(),
                    bot_name: responder.name.clone(),
                    bot_shape: responder.shape.clone(),
                    bot_color: responder.color.clone(),
                    bot_provider: responder.provider.clone(),
                }))
                .await;
            let _ = tx
                .send(send_ev(ThreadStreamEvent::WorkingBotsUpdated {
                    thread_id: thread.id.clone(),
                    bots: vec![working_bot_from_bot(&responder, None)],
                }))
                .await;

            let mut history = db.list_thread_messages(&thread.id).unwrap_or_default();
            history.extend(turn_transcript.iter().cloned());
            let skills = db.list_skills(&responder.id).unwrap_or_default();
            let ws_ctx = build_thread_bot_context(&db, &responder, &thread);
            let (art_tx, mut art_rx) = mpsc::channel::<(Artifact, bool)>(16);
            let art_hook =
                llm::ArtifactToolHook::new("thread", Some(root_thread_id.clone()), Some(art_tx));
            let mut llm_rx = llm::stream_thread_reply(
                responder.clone(),
                thread.clone(),
                history,
                skills,
                settings.clone(),
                ws_ctx,
                Some(db.clone()),
                Some(art_hook.clone()),
            );

            let mut full_text = String::new();
            let mut art_filter = artifacts::ArtifactBlockStreamFilter::new();
            let mut had_error = false;
            loop {
                tokio::select! {
                    biased;
                    Some((art, auto_open)) = art_rx.recv() => {
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            }))
                            .await;
                    }
                    chunk = llm_rx.recv() => {
                        let Some(chunk) = chunk else { break; };
                        match chunk {
                            Ok(delta) => {
                                full_text.push_str(&delta);
                                // In main threads, do not stream raw bot prose deltas to the chat
                                if !is_main_thread {
                                    let visible = art_filter.push(&delta);
                                    if !visible.is_empty()
                                        && tx
                                            .send(send_ev(ThreadStreamEvent::BotDelta {
                                                bot_id: responder.id.clone(),
                                                text: visible,
                                            }))
                                            .await
                                            .is_err()
                                    {
                                        return;
                                    }
                                }
                            }
                            Err(err) => {
                                had_error = true;
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::Error {
                                        bot_id: Some(responder.id.clone()),
                                        error: err,
                                    }))
                                    .await;
                                break;
                            }
                        }
                    }
                }
            }
            while let Ok((art, auto_open)) = art_rx.try_recv() {
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                        artifact: art,
                        auto_open,
                    }))
                    .await;
            }
            if !is_main_thread && !had_error {
                let tail = art_filter.finish();
                if !tail.is_empty() {
                    let _ = tx
                        .send(send_ev(ThreadStreamEvent::BotDelta {
                            bot_id: responder.id.clone(),
                            text: tail,
                        }))
                        .await;
                }
            }

            if had_error {
                continue;
            }

            let (stripped_content, artifact_blocks) = artifacts::parse_artifact_blocks(&full_text);
            let final_content = if stripped_content.trim().is_empty() {
                if !artifact_blocks.is_empty() {
                    "Opened in Viewer.".to_string()
                } else {
                    "Done.".to_string()
                }
            } else {
                stripped_content
            };
            let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, &all_bots);
            let tool_art_ids = art_hook.take_created_ids();

            if is_main_thread {
                // Keep full bot output in memory only so downstream handoff hops have full context
                turn_transcript.push(ThreadMessage {
                    id: format!("mem-{}", Uuid::new_v4()),
                    thread_id: thread.id.clone(),
                    sender_type: "bot".to_string(),
                    sender_bot_id: Some(responder.id.clone()),
                    sender_name: responder.name.clone(),
                    sender_shape: Some(responder.shape.clone()),
                    sender_color: Some(responder.color.clone()),
                    sender_provider: responder.provider.clone(),
                    content: final_content.clone(),
                    reply_to_id: None,
                    mentions: reply_mentions.clone(),
                    attachments: vec![],
                    reactions: vec![],
                    metadata: None,
                    request_id: String::new(),
                    created_at: Utc::now().to_rfc3339(),
                    side_thread_id: None,
                    side_thread_reply_count: 0,
                    decision_count: 0,
                    open_decision_count: 0,
                    artifacts: vec![],
                });
                replied_bot_ids.push(responder.id.clone());

                let extracted = orchestrator::extract_decisions_from_markdown(&final_content);
                let cleaned = orchestrator::strip_decision_sections(&final_content);
                let sig = orchestrator::extract_status_summary(&final_content, &responder.name);

                let status_text = if cleaned.trim().is_empty() {
                    String::new()
                } else if cleaned.trim().chars().count() <= 280 && reply_mentions.is_empty() {
                    cleaned.trim().to_string()
                } else {
                    sig.summary.clone()
                };

                let mut status_msg_id: Option<String> = None;
                if !status_text.is_empty()
                    || extracted.is_empty()
                    || !artifact_blocks.is_empty()
                    || !tool_art_ids.is_empty()
                {
                    let effective_text = if status_text.is_empty() {
                        if !artifact_blocks.is_empty() || !tool_art_ids.is_empty() {
                            "Shared an artifact in the Viewer.".to_string()
                        } else {
                            "Working on it.".to_string()
                        }
                    } else {
                        status_text
                    };
                    if let Ok(mut status_msg) = db.insert_thread_message(
                        &thread.id,
                        "bot",
                        Some(responder.id.clone()),
                        &responder.name,
                        Some(responder.shape.clone()),
                        Some(responder.color.clone()),
                        responder.provider.clone(),
                        &effective_text,
                        None,
                        vec![],
                        vec![],
                        Some(json!({
                            "kind": "status_update",
                            "status": sig.status,
                            "summary": effective_text
                        })),
                        true,
                    ) {
                        status_msg_id = Some(status_msg.id.clone());
                        let mut attached = db
                            .attach_artifacts_to_message(&tool_art_ids, &status_msg.id)
                            .unwrap_or_default();
                        if !artifact_blocks.is_empty() {
                            let persisted = artifacts::persist_parsed_artifact_blocks(
                                &db,
                                "thread",
                                Some(&root_thread_id),
                                Some(&status_msg.id),
                                Some(&responder.id),
                                &artifact_blocks,
                            );
                            for (art, auto_open) in persisted {
                                attached.push(art.clone());
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                                        artifact: art,
                                        auto_open,
                                    }))
                                    .await;
                            }
                        }
                        status_msg.artifacts = attached;
                        thread = db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::BotDone {
                                message: status_msg,
                                thread: thread.clone(),
                            }))
                            .await;
                    }
                }

                if !extracted.is_empty() {
                    if let Ok((all_matched, newly_created)) = db.ensure_decisions_from_extracted(
                        &thread.id,
                        status_msg_id.as_deref(),
                        &extracted,
                        None,
                    ) {
                        if !all_matched.is_empty() {
                            if let Ok(all_decisions) =
                                db.list_thread_decisions(&root_thread_id, None)
                            {
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::DecisionsUpdated {
                                        thread_id: root_thread_id.clone(),
                                        decisions: all_decisions,
                                    }))
                                    .await;
                            }
                        }
                        for dec in newly_created {
                            if let Ok(dec_msg) = db.insert_thread_message(
                                &thread.id,
                                "bot",
                                Some(responder.id.clone()),
                                &responder.name,
                                Some(responder.shape.clone()),
                                Some(responder.color.clone()),
                                responder.provider.clone(),
                                &dec.title,
                                status_msg_id.clone(),
                                vec![],
                                vec![],
                                Some(json!({
                                    "kind": "decision_needed",
                                    "decision_id": dec.id,
                                    "decision_title": dec.title,
                                    "summary": dec.summary,
                                    "status": dec.status
                                })),
                                true,
                            ) {
                                thread =
                                    db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::BotDone {
                                        message: dec_msg,
                                        thread: thread.clone(),
                                    }))
                                    .await;
                            }
                        }
                    }
                }

                let handoff_source_id = status_msg_id
                    .as_deref()
                    .unwrap_or(user_msg_id.as_str());
                enqueue_handoffs(
                    &responder,
                    handoff_source_id,
                    &final_content,
                    &reply_mentions,
                    0,
                    &thread,
                    &replied_bot_ids,
                    &mut queued_bot_ids,
                    &mut handoff_queue,
                );
            } else if let Ok(mut bot_msg) = db.insert_thread_message(
                &thread.id,
                "bot",
                Some(responder.id.clone()),
                &responder.name,
                Some(responder.shape.clone()),
                Some(responder.color.clone()),
                responder.provider.clone(),
                &final_content,
                None,
                reply_mentions.clone(),
                vec![],
                None,
                true,
            ) {
                let mut attached = db
                    .attach_artifacts_to_message(&tool_art_ids, &bot_msg.id)
                    .unwrap_or_default();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &db,
                        "thread",
                        Some(&root_thread_id),
                        Some(&bot_msg.id),
                        Some(&responder.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        attached.push(art.clone());
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            }))
                            .await;
                    }
                }
                bot_msg.artifacts = attached;
                replied_bot_ids.push(responder.id.clone());
                thread = db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::BotDone {
                        message: bot_msg.clone(),
                        thread: thread.clone(),
                    }))
                    .await;

                // Extract decisions from the bot's reply and broadcast if any were found
                if thread.decision_id.is_none() {
                    if let Ok(extracted) = db.ensure_decisions_for_message(
                        &thread.id,
                        &bot_msg.id,
                        &final_content,
                        current_side_thread_id.as_deref(),
                    ) {
                        if !extracted.is_empty() {
                            if let Ok(all_decisions) =
                                db.list_thread_decisions(&root_thread_id, None)
                            {
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::DecisionsUpdated {
                                        thread_id: root_thread_id.clone(),
                                        decisions: all_decisions,
                                    }))
                                    .await;
                            }
                        }
                    }
                }

                // Queue handoffs for any @mentioned participant bots (up to 2 hops)
                enqueue_handoffs(
                    &responder,
                    &bot_msg.id,
                    &final_content,
                    &reply_mentions,
                    0,
                    &thread,
                    &replied_bot_ids,
                    &mut queued_bot_ids,
                    &mut handoff_queue,
                );
            }
        }

        // Bounded 2-hop self-orchestration handoff queue: drop raw bot-to-bot chatter completely,
        // updating only the status handoff card and emitting decision_needed cards if decisions arise.
        while let Some(task) = handoff_queue.pop_front() {
            if replied_bot_ids.contains(&task.to_bot_id) {
                continue;
            }
            let Some(responder) = all_bots.iter().find(|b| b.id == task.to_bot_id).cloned() else {
                continue;
            };
            if responder.role == "chief_of_staff" {
                continue;
            }

            // 1. Immediately insert and emit pickup trail card message
            let mut pickup_meta = json!({
                "kind": "handoff_pickup",
                "status": "in_progress",
                "from_bot_id": task.from_bot.id,
                "from_bot_name": task.from_bot.name,
                "from_bot_shape": task.from_bot.shape,
                "from_bot_color": task.from_bot.color,
                "to_bot_id": responder.id,
                "to_bot_name": responder.name,
                "to_bot_shape": responder.shape,
                "to_bot_color": responder.color,
                "source_message_id": task.source_message_id,
                "source_thread_id": thread.id,
                "source_thread_slug": thread.slug,
                "task_summary": task.task_summary,
            });
            let pickup_content = format!(
                "Picking this up from @{} — {}",
                task.from_bot.name, task.task_summary
            );
            let pickup_msg = match db.insert_thread_message(
                &thread.id,
                "bot",
                Some(responder.id.clone()),
                &responder.name,
                Some(responder.shape.clone()),
                Some(responder.color.clone()),
                responder.provider.clone(),
                &pickup_content,
                Some(task.source_message_id.clone()),
                vec![],
                vec![],
                Some(pickup_meta.clone()),
                false,
            ) {
                Ok(m) => {
                    thread = db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                    let _ = tx
                        .send(send_ev(ThreadStreamEvent::BotDone {
                            message: m.clone(),
                            thread: thread.clone(),
                        }))
                        .await;
                    Some(m)
                }
                Err(_) => None,
            };

            // 2. Run handed-off bot silently (no raw BotDelta chatter, no handoff_response stored)
            let _ = tx
                .send(send_ev(ThreadStreamEvent::BotThinking {
                    bot_id: responder.id.clone(),
                    bot_name: responder.name.clone(),
                    bot_shape: responder.shape.clone(),
                    bot_color: responder.color.clone(),
                    bot_provider: responder.provider.clone(),
                }))
                .await;
            let _ = tx
                .send(send_ev(ThreadStreamEvent::WorkingBotsUpdated {
                    thread_id: thread.id.clone(),
                    bots: vec![working_bot_from_bot(
                        &responder,
                        if task.task_summary.trim().is_empty() {
                            None
                        } else {
                            Some(task.task_summary.clone())
                        },
                    )],
                }))
                .await;

            let mut history = db.list_thread_messages(&thread.id).unwrap_or_default();
            history.extend(turn_transcript.iter().cloned());
            let skills = db.list_skills(&responder.id).unwrap_or_default();
            let ws_ctx = build_thread_bot_context(&db, &responder, &thread);
            let (art_tx, mut art_rx) = mpsc::channel::<(Artifact, bool)>(16);
            let art_hook =
                llm::ArtifactToolHook::new("thread", Some(root_thread_id.clone()), Some(art_tx));
            let mut llm_rx = llm::stream_thread_reply(
                responder.clone(),
                thread.clone(),
                history,
                skills,
                settings.clone(),
                ws_ctx,
                Some(db.clone()),
                Some(art_hook.clone()),
            );

            let mut full_text = String::new();
            let mut had_error = false;
            loop {
                tokio::select! {
                    biased;
                    Some((art, auto_open)) = art_rx.recv() => {
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            }))
                            .await;
                    }
                    chunk = llm_rx.recv() => {
                        let Some(chunk) = chunk else { break; };
                        match chunk {
                            Ok(delta) => {
                                full_text.push_str(&delta);
                            }
                            Err(err) => {
                                had_error = true;
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::Error {
                                        bot_id: Some(responder.id.clone()),
                                        error: err,
                                    }))
                                    .await;
                                break;
                            }
                        }
                    }
                }
            }
            while let Ok((art, auto_open)) = art_rx.try_recv() {
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                        artifact: art,
                        auto_open,
                    }))
                    .await;
            }

            if had_error {
                if let Some(ref pmsg) = pickup_msg {
                    if let Some(obj) = pickup_meta.as_object_mut() {
                        obj.insert("status".to_string(), json!("failed"));
                    }
                    if let Ok(Some(updated_pickup)) =
                        db.update_thread_message_metadata(&pmsg.id, pickup_meta)
                    {
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::MessageUpdated {
                                message: updated_pickup,
                            }))
                            .await;
                    }
                }
                continue;
            }

            let (stripped_content, artifact_blocks) = artifacts::parse_artifact_blocks(&full_text);
            let final_content = if stripped_content.trim().is_empty() {
                if !artifact_blocks.is_empty() {
                    "Opened in Viewer.".to_string()
                } else {
                    "Done.".to_string()
                }
            } else {
                stripped_content
            };
            let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, &all_bots);
            let tool_art_ids = art_hook.take_created_ids();

            // Preserve full output in memory only for any subsequent hop
            turn_transcript.push(ThreadMessage {
                id: format!("mem-{}", Uuid::new_v4()),
                thread_id: thread.id.clone(),
                sender_type: "bot".to_string(),
                sender_bot_id: Some(responder.id.clone()),
                sender_name: responder.name.clone(),
                sender_shape: Some(responder.shape.clone()),
                sender_color: Some(responder.color.clone()),
                sender_provider: responder.provider.clone(),
                content: final_content.clone(),
                reply_to_id: Some(task.source_message_id.clone()),
                mentions: reply_mentions.clone(),
                attachments: vec![],
                reactions: vec![],
                metadata: None,
                request_id: String::new(),
                created_at: Utc::now().to_rfc3339(),
                side_thread_id: None,
                side_thread_reply_count: 0,
                decision_count: 0,
                open_decision_count: 0,
                artifacts: vec![],
            });
            replied_bot_ids.push(responder.id.clone());

            let sig = orchestrator::extract_status_summary(&final_content, &responder.name);
            let final_status = if sig.status == "blocked" {
                "blocked"
            } else {
                "completed"
            };

            // 3. Update pickup card with concise outcome_summary (never insert raw handoff_response)
            let pickup_msg_id = pickup_msg.as_ref().map(|m| m.id.clone());
            if let Some(ref pmsg) = pickup_msg {
                if let Some(obj) = pickup_meta.as_object_mut() {
                    obj.insert("status".to_string(), json!(final_status));
                    if !sig.summary.is_empty() {
                        obj.insert("outcome_summary".to_string(), json!(sig.summary));
                    }
                }
                if let Ok(Some(mut updated_pickup)) =
                    db.update_thread_message_metadata(&pmsg.id, pickup_meta)
                {
                    let mut attached = db
                        .attach_artifacts_to_message(&tool_art_ids, &pmsg.id)
                        .unwrap_or_default();
                    if !artifact_blocks.is_empty() {
                        let persisted = artifacts::persist_parsed_artifact_blocks(
                            &db,
                            "thread",
                            Some(&root_thread_id),
                            Some(&pmsg.id),
                            Some(&responder.id),
                            &artifact_blocks,
                        );
                        for (art, auto_open) in persisted {
                            attached.push(art.clone());
                            let _ = tx
                                .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                                    artifact: art,
                                    auto_open,
                                }))
                                .await;
                        }
                    }
                    updated_pickup.artifacts = attached;
                    let _ = tx
                        .send(send_ev(ThreadStreamEvent::MessageUpdated {
                            message: updated_pickup,
                        }))
                        .await;
                }
            } else if !artifact_blocks.is_empty() {
                let persisted = artifacts::persist_parsed_artifact_blocks(
                    &db,
                    "thread",
                    Some(&root_thread_id),
                    None,
                    Some(&responder.id),
                    &artifact_blocks,
                );
                for (art, auto_open) in persisted {
                    let _ = tx
                        .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }))
                        .await;
                }
            }

            // 4. Extract decisions from the handoff reply and surface inline decision_needed cards
            if thread.decision_id.is_none() {
                let extracted = orchestrator::extract_decisions_from_markdown(&final_content);
                if !extracted.is_empty() {
                    if let Ok((all_matched, newly_created)) = db.ensure_decisions_from_extracted(
                        &root_thread_id,
                        pickup_msg_id.as_deref(),
                        &extracted,
                        current_side_thread_id.as_deref(),
                    ) {
                        if !all_matched.is_empty() {
                            if let Ok(all_decisions) =
                                db.list_thread_decisions(&root_thread_id, None)
                            {
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::DecisionsUpdated {
                                        thread_id: root_thread_id.clone(),
                                        decisions: all_decisions,
                                    }))
                                    .await;
                            }
                        }
                        for dec in newly_created {
                            if let Ok(dec_msg) = db.insert_thread_message(
                                &thread.id,
                                "bot",
                                Some(responder.id.clone()),
                                &responder.name,
                                Some(responder.shape.clone()),
                                Some(responder.color.clone()),
                                responder.provider.clone(),
                                &dec.title,
                                pickup_msg_id.clone(),
                                vec![],
                                vec![],
                                Some(json!({
                                    "kind": "decision_needed",
                                    "decision_id": dec.id,
                                    "decision_title": dec.title,
                                    "summary": dec.summary,
                                    "status": dec.status
                                })),
                                true,
                            ) {
                                thread =
                                    db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                                let _ = tx
                                    .send(send_ev(ThreadStreamEvent::BotDone {
                                        message: dec_msg,
                                        thread: thread.clone(),
                                    }))
                                    .await;
                            }
                        }
                    }
                }
            }

            // Allow up to 2 hops
            let next_source_id = pickup_msg_id
                .as_deref()
                .unwrap_or(task.source_message_id.as_str());
            enqueue_handoffs(
                &responder,
                next_source_id,
                &final_content,
                &reply_mentions,
                task.hop,
                &thread,
                &replied_bot_ids,
                &mut queued_bot_ids,
                &mut handoff_queue,
            );
        }

        thread = db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
        let _ = tx
            .send(send_ev(ThreadStreamEvent::StreamComplete { thread }))
            .await;
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn respond_acp_permission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AcpPermissionDecisionReq>,
) -> Response {
    let ok = state.acp_swarm.resolve_permission(
        &id,
        &req.request_id,
        &req.outcome,
        req.option_id.as_deref(),
    );
    if ok {
        Json(json!({ "ok": true })).into_response()
    } else {
        err_resp(
            StatusCode::NOT_FOUND,
            "Pending ACP permission request not found".into(),
        )
    }
}

async fn cancel_acp_turn(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let cancelled = state.acp_swarm.cancel_thread(&id);
    Json(json!({ "cancelled": cancelled })).into_response()
}

async fn regenerate_thread_message_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<RegenerateMessageReq>>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    let thread = state
        .db
        .get_thread(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Thread not found".into()))?;

    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if settings.agent_engine == "antigravity"
        && thread.execution_mode == "acp_swarm"
        && thread.parent_thread_id.is_none()
        && thread.decision_id.is_none()
    {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Antigravity Swarm threads use manual follow-ups or retry rather than automatic regeneration"
                .into(),
        ));
    }

    let existing_msgs = state
        .db
        .list_thread_messages(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_idx = if let Some(mid) = req.message_id {
        existing_msgs
            .iter()
            .position(|m| m.id == mid && m.sender_type == "bot")
    } else {
        existing_msgs
            .iter()
            .rposition(|m| m.sender_type == "bot")
    }
    .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Bot thread message not found".into()))?;

    let target_msg = existing_msgs[target_idx].clone();
    let bot_id = target_msg
        .sender_bot_id
        .clone()
        .ok_or_else(|| err_resp(StatusCode::BAD_REQUEST, "Message has no sender bot".into()))?;
    let responder = state
        .db
        .get_bot(&bot_id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Sender bot not found".into()))?;

    let history_before = existing_msgs[..target_idx].to_vec();
    let skills = state
        .db
        .list_skills(&responder.id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let all_bots = state.db.list_bots().unwrap_or_default();
    let ws_ctx = build_thread_bot_context(&state.db, &responder, &thread);

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let db = state.db.clone();

    tokio::spawn(async move {
        let send_ev = |ev: ThreadStreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };

        let _ = tx
            .send(send_ev(ThreadStreamEvent::BotThinking {
                bot_id: responder.id.clone(),
                bot_name: responder.name.clone(),
                bot_shape: responder.shape.clone(),
                bot_color: responder.color.clone(),
                bot_provider: responder.provider.clone(),
            }))
            .await;
        let _ = tx
            .send(send_ev(ThreadStreamEvent::WorkingBotsUpdated {
                thread_id: thread.id.clone(),
                bots: vec![working_bot_from_bot(&responder, None)],
            }))
            .await;

        let root_thread_id = thread
            .parent_thread_id
            .clone()
            .unwrap_or_else(|| thread.id.clone());
        let (art_tx, mut art_rx) = mpsc::channel::<(Artifact, bool)>(16);
        let art_hook =
            llm::ArtifactToolHook::new("thread", Some(root_thread_id.clone()), Some(art_tx));
        let mut llm_rx = llm::stream_thread_reply(
            responder.clone(),
            thread.clone(),
            history_before,
            skills,
            settings,
            ws_ctx,
            Some(db.clone()),
            Some(art_hook.clone()),
        );

        let mut full_text = String::new();
        let mut art_filter = artifacts::ArtifactBlockStreamFilter::new();
        loop {
            tokio::select! {
                biased;
                Some((art, auto_open)) = art_rx.recv() => {
                    let _ = tx
                        .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }))
                        .await;
                }
                chunk = llm_rx.recv() => {
                    let Some(chunk) = chunk else { break; };
                    match chunk {
                        Ok(delta) => {
                            full_text.push_str(&delta);
                            let visible = art_filter.push(&delta);
                            if !visible.is_empty()
                                && tx
                                    .send(send_ev(ThreadStreamEvent::BotDelta {
                                        bot_id: responder.id.clone(),
                                        text: visible,
                                    }))
                                    .await
                                    .is_err()
                            {
                                return;
                            }
                        }
                        Err(err) => {
                            let _ = tx
                                .send(send_ev(ThreadStreamEvent::Error {
                                    bot_id: Some(responder.id.clone()),
                                    error: err,
                                }))
                                .await;
                            return;
                        }
                    }
                }
            }
        }
        while let Ok((art, auto_open)) = art_rx.try_recv() {
            let _ = tx
                .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                    artifact: art,
                    auto_open,
                }))
                .await;
        }
        let tail = art_filter.finish();
        if !tail.is_empty() {
            let _ = tx
                .send(send_ev(ThreadStreamEvent::BotDelta {
                    bot_id: responder.id.clone(),
                    text: tail,
                }))
                .await;
        }

        let (stripped_content, artifact_blocks) = artifacts::parse_artifact_blocks(&full_text);
        let final_content = if stripped_content.trim().is_empty() {
            if !artifact_blocks.is_empty() {
                "Opened in Viewer.".to_string()
            } else {
                "Done.".to_string()
            }
        } else {
            stripped_content
        };
        let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, &all_bots);

        match db.replace_thread_message_content(&target_msg.id, &final_content, reply_mentions) {
            Ok(Some(mut updated_msg)) => {
                let tool_art_ids = art_hook.take_created_ids();
                let mut attached = db
                    .attach_artifacts_to_message(&tool_art_ids, &updated_msg.id)
                    .unwrap_or_default();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &db,
                        "thread",
                        Some(&root_thread_id),
                        Some(&updated_msg.id),
                        Some(&responder.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        attached.push(art.clone());
                        let _ = tx
                            .send(send_ev(ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            }))
                            .await;
                    }
                }
                if !attached.is_empty() {
                    updated_msg.artifacts = attached;
                }
                let updated_thread = db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::BotDone {
                        message: updated_msg,
                        thread: updated_thread.clone(),
                    }))
                    .await;
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::StreamComplete {
                        thread: updated_thread,
                    }))
                    .await;
            }
            Ok(None) => {
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::Error {
                        bot_id: Some(responder.id.clone()),
                        error: "Thread message not found".into(),
                    }))
                    .await;
            }
            Err(e) => {
                let _ = tx
                    .send(send_ev(ThreadStreamEvent::Error {
                        bot_id: Some(responder.id.clone()),
                        error: e,
                    }))
                    .await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

// ============================================================================
// Workspace Context Helper
// ============================================================================

pub(crate) fn build_bot_workspace_context(db: &Database, bot: &Bot) -> Option<String> {
    let mut connected_apps: Vec<String> = Vec::new();
    if let Ok(global_conns) = db.list_connectors(None) {
        for c in global_conns {
            if c.connected && !connected_apps.contains(&c.name) {
                connected_apps.push(c.name);
            }
        }
    }
    if let Ok(bot_conns) = db.list_connectors(Some(&bot.id)) {
        for c in bot_conns {
            if c.connected && !connected_apps.contains(&c.name) {
                connected_apps.push(c.name);
            }
        }
    }

    // Labels ONLY — NEVER pass passwords or usernames into LLM context!
    let mut vault_labels: Vec<String> = Vec::new();
    if let Ok(entries) = db.list_vault(None) {
        for entry in entries {
            let applies = entry.bot_id.is_none() || entry.bot_id.as_deref() == Some(bot.id.as_str());
            if applies && !entry.label.trim().is_empty() && !vault_labels.contains(&entry.label) {
                vault_labels.push(entry.label);
            }
        }
    }

    llm::build_workspace_context(bot, &connected_apps, &vault_labels)
}

pub(crate) fn build_thread_bot_context(
    db: &Database,
    bot: &Bot,
    thread: &Thread,
) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(ws) = build_bot_workspace_context(db, bot) {
        if !ws.trim().is_empty() {
            parts.push(ws);
        }
    }
    if !thread.projects.is_empty() {
        let mut proj_lines = vec!["ATTACHED PROJECTS (WORKSPACES):".to_string()];
        for (idx, p) in thread.projects.iter().enumerate() {
            let role_tag = if idx == 0 { " (primary working directory)" } else { "" };
            if p.description.trim().is_empty() {
                proj_lines.push(format!("- {}{}: `{}`", p.name, role_tag, p.path));
            } else {
                proj_lines.push(format!(
                    "- {}{}: `{}` — {}",
                    p.name,
                    role_tag,
                    p.path,
                    p.description.trim()
                ));
            }
        }
        proj_lines.push(
            "Read and write project files inside these attached project directories.".to_string(),
        );
        parts.push(proj_lines.join("\n"));
    }
    if let Some(ref dec_id) = thread.decision_id {
        if let Ok(Some(decision)) = db.get_decision(dec_id) {
            if let Ok(Some(parent_thread)) = db.get_thread(&decision.thread_id) {
                let anchored_msg = decision
                    .source_message_id
                    .as_deref()
                    .and_then(|mid| db.get_thread_message(mid).ok().flatten());
                let dec_ctx = orchestrator::build_decision_sub_chat_context(
                    &decision,
                    &parent_thread,
                    anchored_msg.as_ref(),
                );
                if !dec_ctx.trim().is_empty() {
                    parts.push(dec_ctx);
                }
            }
        }
    } else {
        if let Some(ref parent_id) = thread.parent_thread_id {
            if let Ok(Some(parent_thread)) = db.get_thread(parent_id) {
                let anchored_msg = thread
                    .parent_message_id
                    .as_deref()
                    .and_then(|mid| db.get_thread_message(mid).ok().flatten());
                let side_ctx =
                    orchestrator::build_side_thread_context(&parent_thread, anchored_msg.as_ref());
                if !side_ctx.trim().is_empty() {
                    parts.push(side_ctx);
                }
            }
        }
        if thread.parent_thread_id.is_none() {
            parts.push(
                "MAIN THREAD FEED RULES:\n\
                 - The user only sees concise status updates and decisions needing their input in this main thread (raw bot-to-bot chatter is hidden).\n\
                 - Keep your update brief (1-3 sentences on what you completed, what is in progress, or what is blocked).\n\
                 - When handing off concrete work to another participant bot, tag them directly with `@BotName` and state the specific action clearly.\n\
                 - Put any question, trade-off, or choice requiring user input under a `### Open Decisions` heading using concise `- **Title**: summary` bullets — each one becomes an interactive decision thread where the user can discuss it with you."
                    .to_string(),
            );
        } else {
            parts.push(
                "THREAD COLLABORATION:\n\
                 - When handing off concrete work to another participant bot in this thread, tag them directly with `@BotName` and state the specific action clearly.\n\
                 - When surfacing open trade-offs or decisions that need user sign-off, list them under a `### Open Decisions` heading using concise `- **Title**: summary` bullets."
                    .to_string(),
            );
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

// ============================================================================
// Message Regeneration Endpoint
// ============================================================================

async fn regenerate_message_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<RegenerateMessageReq>>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let req = body.map(|Json(r)| r).unwrap_or_default();
    let bot = state
        .db
        .get_bot(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Bot not found".into()))?;

    let existing_msgs = state
        .db
        .list_messages(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_idx = if let Some(mid) = req.message_id {
        existing_msgs
            .iter()
            .position(|m| m.id == mid && m.role == "assistant")
    } else {
        existing_msgs
            .iter()
            .rposition(|m| m.role == "assistant")
    }
    .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Assistant message not found".into()))?;

    let target_msg_id = existing_msgs[target_idx].id.clone();
    // Slice history strictly before the regenerated message
    let history = existing_msgs[..target_idx].to_vec();
    let origin_msg_id = history
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.id.clone());

    let skills = state
        .db
        .list_skills(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let is_chief = bot.role == "chief_of_staff";
    let workspace_ctx = build_bot_workspace_context(&state.db, &bot);
    let (extra_ctx, workspace_bots) = if is_chief {
        let bots = state.db.list_bots().unwrap_or_default();
        let threads = state.db.list_threads().unwrap_or_default();
        let chief_ctx = orchestrator::build_chief_of_staff_context(&bots, &threads);
        let combined = match workspace_ctx {
            Some(ws) => format!("{chief_ctx}\n\n{ws}"),
            None => chief_ctx,
        };
        (Some(combined), bots)
    } else {
        (workspace_ctx, Vec::new())
    };

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let db = state.db.clone();

    tokio::spawn(async move {
        let send_ev = |ev: StreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };

        let _ = tx.send(send_ev(StreamEvent::Thinking {})).await;

        let (art_tx, mut art_rx) = mpsc::channel::<(Artifact, bool)>(16);
        let art_hook = llm::ArtifactToolHook::new("bot", Some(bot.id.clone()), Some(art_tx));
        let mut llm_rx = llm::stream_reply_with_context(
            bot.clone(),
            history,
            skills,
            settings.clone(),
            extra_ctx,
            workspace_bots.clone(),
            Some(db.clone()),
            Some(art_hook.clone()),
        );
        let mut full_text = String::new();
        let mut plan_filter = orchestrator::ThreadPlanStreamFilter::new();
        let mut art_filter = artifacts::ArtifactBlockStreamFilter::new();
        loop {
            tokio::select! {
                biased;
                Some((art, auto_open)) = art_rx.recv() => {
                    let _ = tx
                        .send(send_ev(StreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }))
                        .await;
                }
                chunk = llm_rx.recv() => {
                    let Some(chunk) = chunk else { break; };
                    match chunk {
                        Ok(delta) => {
                            full_text.push_str(&delta);
                            let after_plan = if is_chief {
                                plan_filter.push(&delta)
                            } else {
                                delta
                            };
                            let visible = art_filter.push(&after_plan);
                            if !visible.is_empty()
                                && tx
                                    .send(send_ev(StreamEvent::Delta { text: visible }))
                                    .await
                                    .is_err()
                            {
                                return;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(send_ev(StreamEvent::Error { error: err })).await;
                            return;
                        }
                    }
                }
            }
        }
        while let Ok((art, auto_open)) = art_rx.try_recv() {
            let _ = tx
                .send(send_ev(StreamEvent::ArtifactCreated {
                    artifact: art,
                    auto_open,
                }))
                .await;
        }
        let mut tail = String::new();
        if is_chief {
            let plan_tail = plan_filter.finish();
            if !plan_tail.is_empty() {
                tail.push_str(&art_filter.push(&plan_tail));
            }
        }
        tail.push_str(&art_filter.finish());
        if !tail.is_empty() {
            let _ = tx.send(send_ev(StreamEvent::Delta { text: tail })).await;
        }

        let (raw_final_content, thread_ref) = if is_chief {
            apply_chief_thread_plan(
                &db,
                &bot,
                origin_msg_id,
                &full_text,
                &workspace_bots,
                &settings,
                &tx,
            )
            .await
        } else if full_text.trim().is_empty() {
            ("Done.".to_string(), None)
        } else {
            (full_text, None)
        };

        let (cleaned_content, artifact_blocks) = artifacts::parse_artifact_blocks(&raw_final_content);
        let final_content = if cleaned_content.trim().is_empty() {
            if !artifact_blocks.is_empty() {
                "Opened in Viewer.".to_string()
            } else {
                "Done.".to_string()
            }
        } else {
            cleaned_content
        };

        // Replace in-place preserving id, created_at, and ordering
        match db.replace_message_content(&target_msg_id, &final_content, thread_ref) {
            Ok(Some(mut assistant_msg)) => {
                let tool_art_ids = art_hook.take_created_ids();
                let mut attached = db
                    .attach_artifacts_to_message(&tool_art_ids, &assistant_msg.id)
                    .unwrap_or_default();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &db,
                        "bot",
                        Some(&bot.id),
                        Some(&assistant_msg.id),
                        Some(&bot.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        attached.push(art.clone());
                        let _ = tx
                            .send(send_ev(StreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            }))
                            .await;
                    }
                }
                if !attached.is_empty() {
                    assistant_msg.artifacts = attached;
                }
                if let Ok(Some(updated_bot)) = db.get_bot(&bot.id) {
                    let _ = tx
                        .send(send_ev(StreamEvent::Done {
                            message: assistant_msg,
                            bot: updated_bot,
                        }))
                        .await;
                }
            }
            Ok(None) => {
                let _ = tx
                    .send(send_ev(StreamEvent::Error {
                        error: "Message not found".into(),
                    }))
                    .await;
            }
            Err(e) => {
                let _ = tx.send(send_ev(StreamEvent::Error { error: e })).await;
            }
        }
    });

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

// ============================================================================
// Bot Computer Sandbox Endpoints
// ============================================================================

async fn get_bot_computer(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match computer::get_computer_state(&state.db, &bot, &settings) {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
struct ComputerFileQuery {
    path: String,
}

async fn get_bot_computer_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ComputerFileQuery>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let working_dir = computer::resolve_working_dir(None, &bot, &settings);
    let canonical_root = match fs::canonicalize(&working_dir) {
        Ok(p) => p,
        Err(e) => {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!("Workspace directory is not accessible: {e}"),
            )
        }
    };

    let req_path = q.path.trim();
    if req_path.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Path is required".into());
    }
    let candidate = {
        let p = PathBuf::from(req_path);
        if p.is_absolute() {
            p
        } else {
            canonical_root.join(p)
        }
    };
    let canonical_target = match fs::canonicalize(&candidate) {
        Ok(p) => p,
        Err(_) => return err_resp(StatusCode::NOT_FOUND, "File not found".into()),
    };
    if !canonical_target.starts_with(&canonical_root) {
        return err_resp(
            StatusCode::FORBIDDEN,
            "Access denied: path is outside bot workspace".into(),
        );
    }
    let meta = match fs::metadata(&canonical_target) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    if meta.is_dir() {
        return err_resp(StatusCode::BAD_REQUEST, "Path is a directory".into());
    }

    let file = match fs::File::open(&canonical_target) {
        Ok(f) => f,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let mut buf = Vec::new();
    let mut limited = file.take((MAX_COMPUTER_FILE_BYTES + 1) as u64);
    if let Err(e) = limited.read_to_end(&mut buf) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    let truncated = buf.len() > MAX_COMPUTER_FILE_BYTES;
    if truncated {
        buf.truncate(MAX_COMPUTER_FILE_BYTES);
    }
    let content = String::from_utf8_lossy(&buf).into_owned();
    Json(ComputerFileResponse {
        path: canonical_target.to_string_lossy().to_string(),
        content,
        truncated,
    })
    .into_response()
}

async fn set_bot_computer_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ComputerStatusReq>,
) -> Response {
    let status = req.status.trim();
    if !matches!(status, "awake" | "sleeping" | "asleep") {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Status must be 'awake' or 'sleeping'".into(),
        );
    }
    let updated_bot = match state.db.update_bot(
        &id,
        UpdateBotReq {
            computer_status: Some(status.to_string()),
            ..Default::default()
        },
    ) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match computer::get_computer_state(&state.db, &updated_bot, &settings) {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn exec_bot_computer(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ExecComputerReq>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match computer::exec_or_queue(&state.db, &bot, req, &settings).await {
        Ok((log, requires_approval, updated_bot)) => Json(json!({
            "log": log,
            "requires_approval": requires_approval,
            "bot": updated_bot
        }))
        .into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn approve_computer_log(
    State(state): State<AppState>,
    Path((id, log_id)): Path<(String, String)>,
) -> Response {
    match computer::approve_log(&state.db, &id, &log_id).await {
        Ok((log, bot)) => Json(json!({ "log": log, "bot": bot })).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn reject_computer_log(
    State(state): State<AppState>,
    Path((id, log_id)): Path<(String, String)>,
) -> Response {
    match computer::reject_log(&state.db, &id, &log_id) {
        Ok(log) => Json(json!({ "log": log })).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

// ============================================================================
// Bot Members Endpoints
// ============================================================================

async fn list_bot_members(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_bot_members(&id) {
        Ok(members) => Json(members).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_bot_member(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateBotMemberReq>,
) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.create_bot_member(&id, req) {
        Ok(member) => (StatusCode::CREATED, Json(member)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_bot_member(
    State(state): State<AppState>,
    Path((bot_id, member_id)): Path<(String, String)>,
    Json(req): Json<PatchBotMemberReq>,
) -> Response {
    match state.db.update_bot_member(&bot_id, &member_id, &req.role) {
        Ok(Some(member)) => Json(member).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Member not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_bot_member(
    State(state): State<AppState>,
    Path((bot_id, member_id)): Path<(String, String)>,
) -> Response {
    match state.db.delete_bot_member_for_bot(&bot_id, &member_id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Member not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ============================================================================
// Teach Task Endpoint
// ============================================================================

pub(crate) fn perform_teach_task(
    db: &Database,
    bot_id: &str,
    req: TeachTaskReq,
) -> Result<TeachTaskResponse, (StatusCode, String)> {
    match db.get_bot(bot_id) {
        Ok(Some(_)) => {}
        Ok(None) => return Err((StatusCode::NOT_FOUND, "Bot not found".into())),
        Err(e) => return Err((StatusCode::INTERNAL_SERVER_ERROR, e)),
    }

    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Task name cannot be empty".into()));
    }

    let description = req.description.trim().to_string();
    let cleaned_steps: Vec<String> = req
        .steps
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let instructions = if !cleaned_steps.is_empty() {
        cleaned_steps
            .iter()
            .enumerate()
            .map(|(i, step)| format!("{}. {}", i + 1, step))
            .collect::<Vec<_>>()
            .join("\n")
    } else if !description.is_empty() {
        description.clone()
    } else {
        "Follow this taught task carefully and summarize results concisely.".to_string()
    };

    let skill_req = CreateSkillReq {
        name: name.clone(),
        description,
        instructions: instructions.clone(),
    };

    let routine_req = if req.create_routine {
        let schedule_label = req
            .schedule_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Daily around 9:00 AM")
            .to_string();
        let interval_minutes = req
            .interval_minutes
            .filter(|&m| m > 0)
            .unwrap_or(1440);
        let prompt = format!("Run taught task \"{}\":\n{}", name, instructions);
        Some(CreateRoutineReq {
            title: name,
            schedule_label,
            prompt,
            enabled: true,
            interval_minutes,
        })
    } else {
        None
    };

    db.teach_task_tx(bot_id, skill_req, routine_req)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn teach_task(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<TeachTaskReq>,
) -> Response {
    match perform_teach_task(&state.db, &id, req) {
        Ok(res) => (StatusCode::CREATED, Json(res)).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

// ============================================================================
// macOS Native Apps Bridge Endpoints
// ============================================================================

async fn macos_status(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match macos::get_macos_status(&state.db, &settings) {
        Ok(statuses) => Json(statuses).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn macos_query(
    State(state): State<AppState>,
    Json(req): Json<MacQueryReq>,
) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let res = macos::query_mac_app(&state.db, &settings, req).await;
    Json(res).into_response()
}

// ============================================================================
// Live Updates Polling Endpoint
// ============================================================================

#[derive(Deserialize)]
struct UpdatesQuery {
    since: Option<String>,
}

async fn get_updates(
    State(state): State<AppState>,
    Query(q): Query<UpdatesQuery>,
) -> Response {
    match state.db.list_updates_since(q.since.as_deref().unwrap_or("")) {
        Ok(updates) => Json(updates).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

// ============================================================================
// Artifacts, Workspace Files & Capability-Token Preview Server
// ============================================================================

#[derive(Deserialize, Default)]
struct ListArtifactsQuery {
    scope_type: Option<String>,
    scope_id: Option<String>,
}

async fn list_artifacts_route(
    State(state): State<AppState>,
    Query(q): Query<ListArtifactsQuery>,
) -> Response {
    if let Some(ref st) = q.scope_type {
        if !st.trim().is_empty() {
            if let Err(e) = artifacts::validate_scope_type(st) {
                return err_resp(StatusCode::BAD_REQUEST, e);
            }
        }
    }
    match state
        .db
        .list_artifacts(q.scope_type.as_deref(), q.scope_id.as_deref())
    {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_artifact_route(
    State(state): State<AppState>,
    Json(req): Json<CreateArtifactReq>,
) -> Response {
    match artifacts::create_validated_artifact(&state.db, req) {
        Ok(mut art) => {
            if art.source_type == "file" {
                let _ = artifacts::hydrate_artifact_content(&state.db, &mut art);
            }
            (StatusCode::CREATED, Json(art)).into_response()
        }
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn get_artifact_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let mut art = match state.db.get_artifact(&id) {
        Ok(Some(a)) => a,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Artifact not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if let Err((status, msg)) = artifacts::hydrate_artifact_content(&state.db, &mut art) {
        return err_resp(status, msg);
    }
    Json(art).into_response()
}

async fn update_artifact_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateArtifactReq>,
) -> Response {
    match state.db.update_artifact(&id, req) {
        Ok(Some(art)) => Json(art).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Artifact not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_artifact_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_artifact(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Artifact not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize, Default)]
struct WorkspaceFilesQuery {
    scope_type: Option<String>,
    scope_id: Option<String>,
    root: Option<String>,
    subpath: Option<String>,
}

async fn list_workspace_files_route(
    State(state): State<AppState>,
    Query(q): Query<WorkspaceFilesQuery>,
) -> Response {
    let scope_type = q.scope_type.as_deref().unwrap_or("global");
    match artifacts::list_scoped_workspace_files(
        &state.db,
        scope_type,
        q.scope_id.as_deref(),
        q.root.as_deref(),
        q.subpath.as_deref(),
    ) {
        Ok(resp) => Json(resp).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

fn build_preview_bytes_response(bytes: Vec<u8>, content_type: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response()
}

fn read_preview_file_bounded(path: &std::path::Path) -> Result<Vec<u8>, (StatusCode, String)> {
    let meta = fs::metadata(path)
        .map_err(|_| (StatusCode::NOT_FOUND, "Preview file not found".into()))?;
    if !meta.is_file() {
        return Err((StatusCode::NOT_FOUND, "Preview target is not a file".into()));
    }
    if meta.len() as usize > artifacts::MAX_PREVIEW_ASSET_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "Preview asset exceeds size limit".into(),
        ));
    }
    fs::read(path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("read failed: {e}")))
}

fn serve_preview_impl(
    state: &AppState,
    token: &str,
    subpath: Option<&str>,
    has_trailing_slash: bool,
) -> Response {
    let artifact = match state.db.get_artifact_by_preview_token(token) {
        Ok(Some(a)) => a,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Preview not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    match artifact.source_type.as_str() {
        "directory" => {
            if subpath.is_none() && !has_trailing_slash {
                let loc = format!("/preview/{}/", token);
                return (
                    StatusCode::TEMPORARY_REDIRECT,
                    [(header::LOCATION, loc)],
                )
                    .into_response();
            }
            let Some(ref raw_dir) = artifact.file_path else {
                return err_resp(StatusCode::NOT_FOUND, "Preview directory not configured".into());
            };
            let allowed_roots: Vec<PathBuf> = artifacts::resolve_allowed_workspace_roots(
                &state.db,
                &artifact.scope_type,
                artifact.scope_id.as_deref(),
            )
            .into_iter()
            .map(|r| PathBuf::from(r.path))
            .collect();
            let canon_dir = match artifacts::resolve_contained_path(raw_dir, &allowed_roots) {
                Ok(p) => p,
                Err((status, msg)) => return err_resp(status, msg),
            };
            let rel = subpath.unwrap_or("");
            let asset = match artifacts::resolve_preview_asset(&canon_dir, rel) {
                Ok(p) => p,
                Err((status, msg)) => return err_resp(status, msg),
            };
            let bytes = match read_preview_file_bounded(&asset) {
                Ok(b) => b,
                Err((status, msg)) => return err_resp(status, msg),
            };
            build_preview_bytes_response(bytes, artifacts::guess_mime_type(&asset))
        }
        "inline" => {
            if subpath.is_some() {
                return err_resp(StatusCode::NOT_FOUND, "Preview asset not found".into());
            }
            let mime = match artifact.kind.as_str() {
                "html" => "text/html; charset=utf-8",
                "svg" => "image/svg+xml",
                _ => return err_resp(StatusCode::NOT_FOUND, "Artifact is not previewable".into()),
            };
            let content = artifact.content.unwrap_or_default();
            build_preview_bytes_response(content.into_bytes(), mime)
        }
        "file" => {
            if subpath.is_some() {
                return err_resp(StatusCode::NOT_FOUND, "Preview asset not found".into());
            }
            if !matches!(artifact.kind.as_str(), "html" | "svg" | "website") {
                return err_resp(StatusCode::NOT_FOUND, "Artifact is not previewable".into());
            }
            let Some(ref raw_file) = artifact.file_path else {
                return err_resp(StatusCode::NOT_FOUND, "Preview file not configured".into());
            };
            let allowed_roots: Vec<PathBuf> = artifacts::resolve_allowed_workspace_roots(
                &state.db,
                &artifact.scope_type,
                artifact.scope_id.as_deref(),
            )
            .into_iter()
            .map(|r| PathBuf::from(r.path))
            .collect();
            let canon_file = match artifacts::resolve_contained_path(raw_file, &allowed_roots) {
                Ok(p) => p,
                Err((status, msg)) => return err_resp(status, msg),
            };
            let bytes = match read_preview_file_bounded(&canon_file) {
                Ok(b) => b,
                Err((status, msg)) => return err_resp(status, msg),
            };
            build_preview_bytes_response(bytes, artifacts::guess_mime_type(&canon_file))
        }
        _ => err_resp(StatusCode::NOT_FOUND, "Artifact is not previewable".into()),
    }
}

async fn serve_preview_root(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Response {
    serve_preview_impl(&state, &token, None, false)
}

async fn serve_preview_dir_index(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Response {
    serve_preview_impl(&state, &token, None, true)
}

async fn serve_preview_subpath(
    State(state): State<AppState>,
    Path((token, subpath)): Path<(String, String)>,
) -> Response {
    serve_preview_impl(&state, &token, Some(&subpath), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_teach_task_and_workspace_context() {
        let db = Database::open_in_memory().unwrap();
        let bot = db.list_bots().unwrap().remove(0);

        // Teach task with routine enabled (using defaults for schedule_label and interval_minutes)
        let taught = perform_teach_task(
            &db,
            &bot.id,
            TeachTaskReq {
                name: "Morning Triage".into(),
                description: "Check inbox and summarize blockers".into(),
                steps: vec!["Read unread messages".into(), "List top 3 blockers".into()],
                create_routine: true,
                schedule_label: None,
                interval_minutes: None,
            },
        )
        .unwrap();

        assert_eq!(taught.skill.name, "Morning Triage");
        assert!(taught.skill.instructions.contains("1. Read unread messages"));
        assert!(taught.skill.instructions.contains("2. List top 3 blockers"));
        let routine = taught.routine.expect("routine should be created");
        assert_eq!(routine.schedule_label, "Daily around 9:00 AM");
        assert_eq!(routine.interval_minutes, 1440);

        // Verify workspace context includes vault labels ONLY and NEVER passwords
        db.create_vault(CreateVaultReq {
            bot_id: Some(bot.id.clone()),
            label: "Staging Admin".into(),
            url: "https://staging.local".into(),
            username: "admin".into(),
            password: "SUPER_SECRET_PASSWORD_123".into(),
        })
        .unwrap();

        let ws_ctx = build_bot_workspace_context(&db, &bot).unwrap();
        assert!(ws_ctx.contains("Staging Admin"));
        assert!(!ws_ctx.contains("SUPER_SECRET_PASSWORD_123"));

        let settings = db.get_settings().unwrap();
        let sys_prompt = llm::resolve_system_prompt(&bot, &[taught.skill], &settings, Some(&ws_ctx));
        assert!(sys_prompt.contains("Staging Admin"));
        assert!(!sys_prompt.contains("SUPER_SECRET_PASSWORD_123"));
    }

    #[tokio::test]
    async fn test_resolve_decision_posts_main_thread_card_and_sub_chat_context() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            acp_swarm: crate::acp_swarm::AcpSwarmManager::new(),
        };
        let thread = db
            .create_thread(CreateThreadReq {
                title: "API v2".into(),
                slug: None,
                topic: Some("Design API v2".into()),
                participant_ids: vec!["bot-tech-lead".into(), "bot-builder".into()],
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

        let dec = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Pagination style".into(),
                    summary: "Cursor vs offset pagination".into(),
                    side_thread_id: None,
                    source_message_id: None,
                },
            )
            .unwrap();

        let (_, sub_thread, _) = db.open_decision_sub_chat(&dec.id).unwrap().unwrap();
        let bot = db.get_bot("bot-tech-lead").unwrap().unwrap();
        let main_ctx = build_thread_bot_context(&db, &bot, &thread).unwrap();
        assert!(main_ctx.contains("MAIN THREAD FEED RULES"));
        assert!(main_ctx.contains("status updates and decisions"));

        let ctx = build_thread_bot_context(&db, &bot, &sub_thread).unwrap();
        assert!(ctx.contains("DECISION SUB-CHAT CONTEXT"));
        assert!(ctx.contains("Pagination style"));
        assert!(ctx.contains("Cursor vs offset pagination"));

        let resp = update_decision(
            State(state),
            Path(dec.id.clone()),
            Json(UpdateDecisionReq {
                status: Some("resolved".into()),
                resolution: Some("Adopt opaque cursor pagination".into()),
                post_to_main: None,
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        let msgs = db.list_thread_messages(&thread.id).unwrap();
        let resolved_msg = msgs
            .iter()
            .find(|m| {
                m.metadata
                    .as_ref()
                    .and_then(|v| v.get("kind"))
                    .and_then(|v| v.as_str())
                    == Some("decision_resolved")
            })
            .expect("Expected decision_resolved message in main thread");
        assert!(resolved_msg.content.contains("Pagination style"));
        assert!(resolved_msg.content.contains("Adopt opaque cursor pagination"));
        let meta = resolved_msg.metadata.as_ref().unwrap();
        assert_eq!(meta.get("decision_id").and_then(|v| v.as_str()), Some(dec.id.as_str()));
        assert_eq!(meta.get("sub_thread_id").and_then(|v| v.as_str()), Some(sub_thread.id.as_str()));
    }

    #[tokio::test]
    async fn test_artifacts_routes_and_preview_server() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            acp_swarm: crate::acp_swarm::AcpSwarmManager::new(),
        };
        let base = std::env::temp_dir().join(format!("clankers-route-art-{}", Uuid::new_v4()));
        let site = base.join("demo");
        fs::create_dir_all(&site).unwrap();
        fs::write(site.join("index.html"), "<h1>Hello Preview</h1>").unwrap();
        fs::write(site.join("app.css"), "h1 { color: blue; }").unwrap();

        let proj = db
            .create_project(CreateProjectReq {
                name: "DemoProj".into(),
                description: String::new(),
                path: Some(base.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Preview Test".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        // Create directory website artifact
        let art = artifacts::create_validated_artifact(
            &db,
            CreateArtifactReq {
                scope_type: "thread".into(),
                scope_id: Some(thread.id.clone()),
                message_id: None,
                created_by_bot_id: None,
                title: "Demo Site".into(),
                kind: "website".into(),
                source_type: "directory".into(),
                url: None,
                file_path: Some("demo".into()),
                content: None,
                language: None,
                pinned: false,
            },
        )
        .unwrap();

        // /preview/{token} redirects to /preview/{token}/
        let redir = serve_preview_root(State(state.clone()), Path(art.preview_token.clone())).await;
        assert_eq!(redir.status(), StatusCode::TEMPORARY_REDIRECT);

        // /preview/{token}/ serves index.html
        let idx = serve_preview_dir_index(State(state.clone()), Path(art.preview_token.clone())).await;
        assert_eq!(idx.status(), StatusCode::OK);
        assert_eq!(
            idx.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );

        // /preview/{token}/app.css serves CSS
        let css = serve_preview_subpath(
            State(state.clone()),
            Path((art.preview_token.clone(), "app.css".into())),
        )
        .await;
        assert_eq!(css.status(), StatusCode::OK);
        assert_eq!(
            css.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
            Some("text/css; charset=utf-8")
        );

        // Path traversal rejected
        let bad = serve_preview_subpath(
            State(state.clone()),
            Path((art.preview_token.clone(), "../secret.txt".into())),
        )
        .await;
        assert_eq!(bad.status(), StatusCode::FORBIDDEN);

        // Unknown token -> 404
        let missing = serve_preview_root(State(state), Path("nonexistent-token".into())).await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let _ = fs::remove_dir_all(&base);
    }
}
