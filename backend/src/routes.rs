use crate::artifacts;
use crate::computer;
use crate::db::Database;
use crate::guide_store;
use crate::integrations;
use crate::llm;
use crate::lsp;
use crate::macos;
use crate::models::*;
use crate::orchestrator;
use crate::pr_guide;
use crate::runs::{RunEvent, RunManager};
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
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

const MAX_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub runs: RunManager,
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
        .route("/api/computer/cloud/status", get(get_cloud_computer_status))
        .route("/api/computer/cloud/start", post(start_cloud_computer))
        .route("/api/computer/cloud/stop", post(stop_cloud_computer))
        .route("/api/computer/cloud/test", post(test_cloud_computer))
        .route("/api/bots/{id}/members", get(list_bot_members).post(create_bot_member))
        .route(
            "/api/bots/{id}/members/{member_id}",
            patch(update_bot_member).delete(delete_bot_member),
        )
        .route("/api/bots/{id}/teach", post(teach_task))
        .route("/api/bots/{id}/teach/analyze", post(analyze_teach_media_route))
        .route("/api/macos/status", get(macos_status))
        .route("/api/macos/query", post(macos_query))
        .route("/api/events/updates", get(get_updates))
        .route("/api/action-cards", get(list_action_cards))
        .route("/api/agents/tasks", get(list_agent_tasks))
        .route("/api/runs/active", get(list_active_runs))
        .route("/api/bots/{id}/run/stream", get(attach_bot_run_stream))
        .route("/api/bots/{id}/stop", post(stop_bot_run))
        .route("/api/bots/{id}/context", get(get_bot_context_usage))
        .route("/api/bots/{id}/context/reset", post(reset_bot_context))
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
        .route("/api/lessons", get(list_lessons_route).post(create_lesson_route))
        .route("/api/lessons/{id}", patch(update_lesson_route).delete(delete_lesson_route))
        .route("/api/eval/summary", get(get_eval_summary_route))
        .route("/api/connectors", get(list_global_connectors))
        .route("/api/connectors/{id}/toggle", post(toggle_connector))
        .route("/api/connectors/{id}/credentials", patch(update_connector_credentials))
        .route("/api/connectors/{id}", delete(delete_connector))
        .route("/api/bots/{id}/connectors", get(list_bot_connectors).post(add_bot_connector))
        .route("/api/vault", get(list_vault).post(create_vault))
        .route("/api/vault/{id}", patch(update_vault).delete(delete_vault))
        .route("/api/settings", get(get_settings).patch(patch_settings))
        .route("/api/integrations/status", get(integrations_status))
        .route("/api/integrations/models", get(integrations_models))
        .route("/api/integrations/test", post(test_integration))
        .route("/api/integrations/antigravity/usage", get(antigravity_usage))
        .route("/api/threads", get(list_threads).post(create_thread))
        .route("/api/threads/{id}", get(get_thread).patch(update_thread).delete(delete_thread))
        .route("/api/threads/{id}/workflow", patch(update_thread_workflow))
        .route("/api/threads/{id}/workflow/apply-team", post(apply_workflow_team))
        .route("/api/threads/{id}/workflow/draft-spec", post(draft_thread_spec_stream))
        .route("/api/threads/{id}/workflow/approve-spec", post(approve_thread_spec_stream))
        .route(
            "/api/threads/{id}/workflow/start-implementing",
            post(start_implementing_stream),
        )
        .route(
            "/api/threads/{id}/workflow/request-changes",
            post(request_spec_changes_stream),
        )
        .route("/api/threads/{id}/workflow/resume", post(resume_thread_workflow_stream))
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
            "/api/decisions/{id}",
            patch(update_decision).delete(delete_decision),
        )
        .route("/api/decisions/{id}/sub-chat", post(open_decision_sub_chat))
        .route("/api/threads/{id}/participants", post(add_thread_participant))
        .route("/api/threads/{id}/participants/{bot_id}", delete(remove_thread_participant))
        .route("/api/threads/{id}/projects", post(add_thread_project))
        .route("/api/threads/{id}/projects/{project_id}", delete(remove_thread_project))
        .route(
            "/api/threads/{id}/worktree",
            get(get_thread_worktree).delete(delete_thread_worktree),
        )
        .route("/api/threads/{id}/worktree/merge", post(merge_thread_worktree))
        .route("/api/threads/{id}/messages", get(list_thread_messages))
        .route("/api/threads/{id}/messages/stream", post(stream_thread_message))
        .route("/api/threads/{id}/run/stream", get(attach_thread_run_stream))
        .route("/api/threads/{id}/stop", post(stop_thread_run))
        .route("/api/threads/{id}/context", get(get_thread_context_usage))
        .route("/api/threads/{id}/context/reset", post(reset_thread_context))
        .route(
            "/api/threads/{id}/messages/regenerate/stream",
            post(regenerate_thread_message_stream),
        )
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
            get(get_artifact_route).delete(delete_artifact_route),
        )
        .route("/api/workspace/files", get(list_workspace_files_route))
        .route("/api/workspace/file", get(get_workspace_file_route))
        .route("/api/lsp/status", get(get_lsp_status_route))
        .route("/api/lsp/symbols", post(post_lsp_symbols_route))
        .route("/api/lsp/hover", post(post_lsp_hover_route))
        .route("/api/lsp/definition", post(post_lsp_definition_route))
        .route("/api/lsp/diagnostics", post(post_lsp_diagnostics_route))
        .route("/api/workspace/guide", get(get_workspace_pr_guide_route))
        .route(
            "/api/workspace/guide/diff",
            get(get_workspace_pr_guide_diff_route),
        )
        .route(
            "/api/workspace/guide/ask",
            post(ask_pr_guide_question_route),
        )
        .route(
            "/api/workspace/guide/review",
            post(post_workspace_guide_review_route),
        )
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

async fn delete_bot(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let _ = state.runs.cancel_scope("bot", &id).await;
    let _ = state.db.delete_agent_runs_for_scope("bot", &id);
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
        Ok(Some((project, mut thread))) => {
            if crate::worktrees::ensure_thread_worktree(&state.db, &thread).is_ok() {
                if let Ok(Some(refreshed)) = state.db.get_thread(&thread.id) {
                    thread = refreshed;
                }
            }
            Json(json!({
                "project": project,
                "thread": thread
            }))
            .into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize, Default)]
struct RemoveWorktreeQuery {
    #[serde(default)]
    force: bool,
}

async fn get_thread_worktree(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.get_thread(&id) {
        Ok(Some(thread)) => Json(crate::worktrees::get_worktree_status(&thread)).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn merge_thread_worktree(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match crate::worktrees::merge_thread_worktree(&state.db, &thread) {
        Ok(resp) => Json(resp).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn delete_thread_worktree(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<RemoveWorktreeQuery>,
) -> Response {
    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match crate::worktrees::remove_thread_worktree(&state.db, &thread, q.force) {
        Ok(message) => Json(json!({ "ok": true, "message": message })).into_response(),
        Err((status, msg)) => err_resp(status, msg),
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
    let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("dm:{id}")).await;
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

fn forward_bot_events_to_sse(
    tx: mpsc::Sender<Result<Event, Infallible>>,
    initial_events: Vec<StreamEvent>,
    mut rx: broadcast::Receiver<RunEvent>,
) {
    tokio::spawn(async move {
        let send_ev = |ev: StreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };
        for ev in initial_events {
            if tx.send(send_ev(ev)).await.is_err() {
                return;
            }
        }
        loop {
            match rx.recv().await {
                Ok(RunEvent::Bot(ev)) => {
                    let is_terminal =
                        matches!(ev, StreamEvent::Done { .. } | StreamEvent::Error { .. });
                    if tx.send(send_ev(ev)).await.is_err() || is_terminal {
                        break;
                    }
                }
                Ok(RunEvent::Thread(_)) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

fn forward_thread_events_to_sse(
    tx: mpsc::Sender<Result<Event, Infallible>>,
    initial_events: Vec<ThreadStreamEvent>,
    mut rx: Option<broadcast::Receiver<RunEvent>>,
) {
    tokio::spawn(async move {
        let send_ev = |ev: ThreadStreamEvent| -> Result<Event, Infallible> {
            Ok(Event::default().data(serde_json::to_string(&ev).unwrap_or_default()))
        };
        for ev in initial_events {
            if tx.send(send_ev(ev)).await.is_err() {
                return;
            }
        }
        let Some(ref mut rx) = rx else {
            return;
        };
        loop {
            match rx.recv().await {
                Ok(RunEvent::Thread(ev)) => {
                    let is_terminal = matches!(ev, ThreadStreamEvent::StreamComplete { .. });
                    if tx.send(send_ev(ev)).await.is_err() || is_terminal {
                        break;
                    }
                }
                Ok(RunEvent::Bot(_)) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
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

    let is_chief = bot.role == "chief_of_staff";
    let (run_rx, initial_events) = state
        .runs
        .start_bot_run(&id, user_msg, is_chief)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    forward_bot_events_to_sse(tx, initial_events, run_rx);

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn list_active_runs(State(state): State<AppState>) -> Response {
    Json(state.runs.list_active_summaries().await).into_response()
}

async fn list_action_cards(State(state): State<AppState>) -> Response {
    match state.db.list_global_action_cards(40) {
        Ok(cards) => Json(cards).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_agent_tasks(State(state): State<AppState>) -> Response {
    match state.db.list_global_agent_tasks(80) {
        Ok(tasks) => Json(tasks).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn stop_bot_run(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let stopped = state.runs.cancel_scope("bot", &id).await;
    Json(json!({ "stopped": stopped })).into_response()
}

async fn stop_thread_run(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let stopped = state.runs.cancel_scope("thread", &id).await;
    Json(json!({ "stopped": stopped })).into_response()
}

async fn get_bot_context_usage(Path(_id): Path<String>) -> Response {
    // TODO(wire-live): wire integrations::get_scope_context_usage
    Json(json!({ "active_tokens": 0, "source": "none", "turns": 0 })).into_response()
}

async fn get_thread_context_usage(Path(_id): Path<String>) -> Response {
    // TODO(wire-live): wire integrations::get_scope_context_usage
    Json(json!({ "active_tokens": 0, "source": "none", "turns": 0 })).into_response()
}

async fn reset_bot_context(Path(id): Path<String>) -> Response {
    let evicted = integrations::evict_acp_sessions_by_scope_prefix(&format!("dm:{id}")).await;
    Json(json!({ "ok": true, "evicted_sessions": evicted })).into_response()
}

async fn reset_thread_context(Path(id): Path<String>) -> Response {
    let evicted =
        integrations::evict_acp_sessions_by_scope_prefix(&format!("thread:{id}:")).await;
    Json(json!({ "ok": true, "evicted_sessions": evicted })).into_response()
}

async fn attach_bot_run_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return Err(err_resp(StatusCode::NOT_FOUND, "Bot not found".into())),
        Err(e) => return Err(err_resp(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    if let Some((summary, run_rx)) = state.runs.subscribe_scope("bot", &id).await {
        let mut initial = vec![StreamEvent::Thinking {}];
        if !summary.streaming_text.is_empty() {
            initial.push(StreamEvent::Delta {
                text: summary.streaming_text,
            });
        }
        forward_bot_events_to_sse(tx, initial, run_rx);
    }
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn attach_thread_run_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let thread = state
        .db
        .get_thread(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Thread not found".into()))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    if let Some((summary, run_rx)) = state.runs.subscribe_scope("thread", &id).await {
        let mut initial = Vec::new();
        if let Some(tb) = summary.thinking_bot {
            initial.push(ThreadStreamEvent::BotThinking {
                bot_id: tb.bot_id,
                bot_name: tb.bot_name,
                bot_shape: tb.bot_shape,
                bot_color: tb.bot_color,
                bot_provider: tb.bot_provider,
            });
        }
        if !summary.working_bots.is_empty() {
            initial.push(ThreadStreamEvent::WorkingBotsUpdated {
                thread_id: id.clone(),
                bots: summary.working_bots,
            });
        }
        let is_main = thread.parent_thread_id.is_none() && thread.decision_id.is_none();
        if !is_main && !summary.streaming_text.is_empty() {
            if let Some(bot_id) = summary.active_bot_id {
                initial.push(ThreadStreamEvent::BotDelta {
                    bot_id,
                    text: summary.streaming_text,
                });
            }
        }
        forward_thread_events_to_sse(tx, initial, Some(run_rx));
    } else {
        forward_thread_events_to_sse(
            tx,
            vec![ThreadStreamEvent::StreamComplete { thread }],
            None,
        );
    }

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

async fn save_attachment_bytes(state: &AppState, req: UploadAttachmentReq) -> Response {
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
    let filename = format!("{}.{}", id, ext);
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
    save_attachment_bytes(&state, req).await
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
    match tokio::fs::remove_file(&path).await {
        Ok(()) => Json(json!({ "deleted": true })).into_response(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            err_resp(StatusCode::NOT_FOUND, "Attachment not found".into())
        }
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

async fn antigravity_usage(
    State(state): State<AppState>,
    Query(q): Query<IntegrationModelsQuery>,
) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let res = integrations::fetch_antigravity_usage(&settings, q.refresh).await;
    Json(res).into_response()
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
        Ok((mut thread, created)) => {
            if crate::worktrees::ensure_thread_worktree(&state.db, &thread).is_ok() {
                if let Ok(Some(refreshed)) = state.db.get_thread(&thread.id) {
                    thread = refreshed;
                }
            }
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

    let (main_message, parent_thread, ready_for_spec, ready_to_resume) =
        if prev.status != "resolved" && updated.status == "resolved" {
            let effects =
                crate::runs::apply_decision_resolved_side_effects(&state.db, &updated, post_to_main);
            (
                effects.main_message,
                effects.parent_thread,
                effects.ready_for_spec,
                effects.ready_to_resume,
            )
        } else {
            (
                None,
                state.db.get_thread(&updated.thread_id).ok().flatten(),
                false,
                false,
            )
        };
    Json(json!({
        "decision": updated,
        "main_message": main_message,
        "parent_thread": parent_thread,
        "ready_for_spec": ready_for_spec,
        "ready_to_resume": ready_to_resume,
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
        Ok(mut thread) => {
            if thread.parent_thread_id.is_some()
                || !thread.projects.is_empty()
                || thread.acp_working_dir.is_some()
            {
                if crate::worktrees::ensure_thread_worktree(&state.db, &thread).is_ok() {
                    if let Ok(Some(refreshed)) = state.db.get_thread(&thread.id) {
                        thread = refreshed;
                    }
                }
            }
            (StatusCode::CREATED, Json(thread)).into_response()
        }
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

async fn delete_thread(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let _ = state.runs.cancel_scope("thread", &id).await;
    let _ = state.db.delete_agent_runs_for_scope("thread", &id);
    if let Ok(Some(thread)) = state.db.get_thread(&id) {
        if thread.parent_thread_id.is_none() && thread.worktree_branch.is_some() {
            let _ = crate::worktrees::remove_thread_worktree(&state.db, &thread, false);
        }
    }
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
    save_attachment_bytes(&state, req).await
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

const SUMMARIZER_SYSTEM_PROMPT: &str = concat!(
    "Summarize this multi-bot thread as concise, scannable Markdown.\n",
    "Rules:\n",
    "- Use only short bullet sections as needed: `### Status`, `### Key Decisions`, `### Next Steps`.\n",
    "- Omit any section that has no concrete items.\n",
    "- Summarize user-facing functionality and outcomes in plain language; omit file paths, commit hashes, symbol names, diff stats, and verbose test logs (Guide already handles file-level technicals).\n",
    "- Keep each bullet concise (one short sentence) and avoid filler or repetition.\n",
    "- Do NOT repeat thread slug, title, topic, message count, or participant header boilerplate.\n",
    "- Never output internal thinking or tool-activity markers.\n",
    "- Separate every heading and list block with a blank line for clean Markdown rendering."
);

fn is_prior_summary_message(m: &ThreadMessage) -> bool {
    let is_summary_kind = m
        .metadata
        .as_ref()
        .and_then(|v| v.get("kind"))
        .and_then(|v| v.as_str())
        == Some("summary");
    is_summary_kind || (m.sender_type == "system" && m.sender_name == "Summary")
}

fn build_summary_transcript(msgs: &[ThreadMessage]) -> String {
    msgs.iter()
        .filter(|m| !is_prior_summary_message(m))
        .filter_map(|m| {
            let cleaned = orchestrator::strip_acp_activity_markers(&m.content);
            if cleaned.is_empty() {
                None
            } else {
                Some(format!("[{}]: {}", m.sender_name, cleaned))
            }
        })
        .rev()
        .take(40)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn build_fallback_summary(msgs: &[ThreadMessage]) -> String {
    let highlights: Vec<String> = msgs
        .iter()
        .filter(|m| m.sender_type != "system" && !is_prior_summary_message(m))
        .filter_map(|m| {
            let cleaned = orchestrator::strip_acp_activity_markers(&m.content);
            let line = cleaned.lines().next()?.trim();
            if line.is_empty() {
                return None;
            }
            let clipped: String = line.chars().take(120).collect();
            let bullet_text = if line.chars().count() > 120 {
                format!("{}...", clipped.trim_end())
            } else {
                clipped
            };
            Some(format!("- **{}**: {}", m.sender_name, bullet_text))
        })
        .rev()
        .take(5)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();

    if highlights.is_empty() {
        "### Highlights\n\n- No messages yet.".to_string()
    } else {
        format!("### Highlights\n\n{}", highlights.join("\n"))
    }
}

fn finalize_summary_text(raw_llm_output: Option<&str>, msgs: &[ThreadMessage]) -> String {
    if let Some(raw) = raw_llm_output {
        let cleaned = orchestrator::strip_acp_activity_markers(raw);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    build_fallback_summary(msgs)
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

    let fallback_summary = || build_fallback_summary(&msgs);
    let transcript = build_summary_transcript(&msgs);

    let summary = if !transcript.is_empty() {
        let participant_names: Vec<String> =
            thread.participants.iter().map(|p| p.name.clone()).collect();
        let summarizer_bot = Bot {
            id: "bot-summarizer".into(),
            name: "Thread Summarizer".into(),
            shape: "star".into(),
            color: "#1884fc".into(),
            description: "Concise thread summarizer".into(),
            system_prompt: SUMMARIZER_SYSTEM_PROMPT.into(),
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
            antigravity_model: None,
            computer_target: "local".into(),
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
            Ok(text) => finalize_summary_text(Some(&text), &msgs),
            Err(_) => fallback_summary(),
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
        Some(json!({ "kind": "summary", "title": "Thread Summary" })),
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

pub(crate) fn working_bot_from_bot(bot: &Bot, activity: Option<String>) -> WorkingBot {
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
    let _initial_thread = state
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

    let (run_rx, initial_events) = state
        .runs
        .start_thread_run(&id, user_msg, mentioned_bot_ids, mention_all, req.target_bot_ids)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

fn collect_recommended_bot_ids(db: &Database, wf: &ThreadWorkflow) -> Vec<String> {
    let mut ids = wf.recommended_bot_ids.clone();
    if let Some(ref team_id) = wf.recommended_team_id {
        if let Ok(Some(team)) = db.get_team(team_id) {
            for m in team.members {
                if !ids.contains(&m.bot_id) {
                    ids.push(m.bot_id);
                }
            }
        }
    }
    ids
}

fn apply_recommended_participants(
    db: &Database,
    thread: &Thread,
    wf: &mut ThreadWorkflow,
) -> (Thread, Vec<ThreadParticipant>) {
    let mut current = thread.clone();
    let mut added = Vec::new();
    for bot_id in collect_recommended_bot_ids(db, wf) {
        if !current.participants.iter().any(|p| p.bot_id == bot_id) {
            if let Ok(Some((participant, updated))) =
                db.add_thread_participant(&current.id, &bot_id, false)
            {
                current = updated;
                added.push(participant);
            }
        }
    }
    wf.team_applied = true;
    wf.updated_at = Utc::now().to_rfc3339();
    if let Ok(Some(updated)) = db.update_thread_workflow(&current.id, Some(wf)) {
        current = updated;
    }
    (current, added)
}

fn lead_target_for_thread(thread: &Thread) -> Vec<String> {
    thread
        .participants
        .iter()
        .find(|p| p.is_lead)
        .or_else(|| thread.participants.first())
        .map(|p| vec![p.bot_id.clone()])
        .unwrap_or_default()
}

fn technical_lead_target_for_thread(db: &Database, thread: &Thread) -> Vec<String> {
    if let Ok(bots) = db.list_bots() {
        if let Some(p) = thread.participants.iter().find(|p| {
            bots.iter()
                .any(|b| b.id == p.bot_id && llm::is_tech_lead_bot(b))
        }) {
            return vec![p.bot_id.clone()];
        }
    }
    lead_target_for_thread(thread)
}

const VALID_WORKFLOW_STAGES: &[&str] = &["intake", "grilling", "spec_review", "implementing", "done"];

async fn update_thread_workflow(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateThreadWorkflowReq>,
) -> Response {
    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let prev_goal = thread
        .workflow
        .as_ref()
        .map(|w| w.goal.trim().to_string())
        .filter(|s| !s.is_empty());
    let prev_auto_title = thread
        .workflow
        .as_ref()
        .and_then(|w| w.auto_thread_title.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut wf = thread.workflow.clone().unwrap_or_else(|| ThreadWorkflow {
        stage: "intake".to_string(),
        goal: thread.title.clone(),
        context_summary: thread.topic.clone(),
        difficulty: "moderate".to_string(),
        risk: "medium".to_string(),
        needs_grill: true,
        updated_at: Utc::now().to_rfc3339(),
        ..Default::default()
    });

    if let Some(s) = req.stage {
        let trimmed = s.trim();
        if !VALID_WORKFLOW_STAGES.contains(&trimmed) {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!(
                    "Invalid workflow stage '{}'. Expected one of: {}.",
                    s,
                    VALID_WORKFLOW_STAGES.join(", ")
                ),
            );
        }
        wf.stage = trimmed.to_string();
    }
    let mut goal_explicitly_set = false;
    if let Some(g) = req.goal {
        let trimmed = g.trim().to_string();
        if !trimmed.is_empty() {
            goal_explicitly_set = true;
            if let Some(ref pg) = prev_goal {
                if !pg.eq_ignore_ascii_case(&trimmed) {
                    wf.goal_version = wf.goal_version.max(1) + 1;
                }
            }
        }
        wf.goal = g;
    }
    if let Some(cs) = req.context_summary {
        wf.context_summary = cs;
    }
    if let Some(d) = req.difficulty {
        wf.difficulty = d;
    }
    if let Some(r) = req.risk {
        wf.risk = r;
    }
    if let Some(ng) = req.needs_grill {
        wf.needs_grill = ng;
    }
    if let Some(rat) = req.rationale {
        wf.rationale = rat;
    }
    if let Some(tid) = req.recommended_team_id {
        wf.recommended_team_id = if tid.trim().is_empty() { None } else { Some(tid) };
    }
    if let Some(tn) = req.recommended_team_name {
        wf.recommended_team_name = if tn.trim().is_empty() { None } else { Some(tn) };
    }
    if let Some(bids) = req.recommended_bot_ids {
        wf.recommended_bot_ids = bids;
    }
    if let Some(bnames) = req.recommended_bot_names {
        wf.recommended_bot_names = bnames;
    }
    if let Some(ta) = req.team_applied {
        wf.team_applied = ta;
    }
    if let Some(sm) = req.spec_markdown {
        wf.spec_markdown = sm;
    }
    wf.updated_at = Utc::now().to_rfc3339();

    if goal_explicitly_set {
        let _ = state.db.sync_thread_title_from_goal(
            &thread,
            &mut wf,
            prev_goal.as_deref(),
            prev_auto_title.as_deref(),
            None,
        );
    }

    match state.db.update_thread_workflow(&id, Some(&wf)) {
        Ok(Some(updated)) => Json(json!({ "thread": updated })).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize, Default)]
struct ApplyWorkflowTeamReq {
    team_id: Option<String>,
}

async fn apply_workflow_team(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let req: ApplyWorkflowTeamReq = if body.iter().all(|b| b.is_ascii_whitespace()) {
        ApplyWorkflowTeamReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(e) => return err_resp(StatusCode::BAD_REQUEST, format!("Invalid JSON body: {e}")),
        }
    };
    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let Some(mut wf) = thread.workflow.clone() else {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Thread does not have a workflow recommendation yet.".into(),
        );
    };

    if let Some(explicit_tid) = req
        .team_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match state.db.get_team(explicit_tid) {
            Ok(Some(_)) => wf.recommended_team_id = Some(explicit_tid.to_string()),
            Ok(None) => {
                return err_resp(
                    StatusCode::NOT_FOUND,
                    format!("Team '{}' not found.", explicit_tid),
                );
            }
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        }
    } else if let Some(ref rec_tid) = wf.recommended_team_id {
        let trimmed = rec_tid.trim();
        if !trimmed.is_empty() {
            match state.db.get_team(trimmed) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return err_resp(
                        StatusCode::NOT_FOUND,
                        format!("Recommended team '{}' not found.", trimmed),
                    );
                }
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        }
    }

    let (mut updated_thread, added) = apply_recommended_participants(&state.db, &thread, &mut wf);
    if !added.is_empty() {
        let names: Vec<String> = added.iter().map(|p| p.name.clone()).collect();
        let _ = state.db.insert_thread_message(
            &id,
            "system",
            None,
            "System",
            None,
            None,
            None,
            &format!("Assigned {} to the thread.", names.join(", ")),
            None,
            vec![],
            vec![],
            None,
            false,
        );
        updated_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(updated_thread);
    }

    Json(json!({
        "thread": updated_thread,
        "added_participants": added
    }))
    .into_response()
}

async fn draft_thread_spec_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let thread = state
        .db
        .get_thread(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Thread not found".into()))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let prompt = "All grill decisions are settled (or ready for review). Synthesize the goal, gathered context, and settled decisions into a clear, actionable implementation specification inside a ```spec-draft ... ``` block so I can review and approve it.";
    let trigger_msg = state
        .db
        .insert_thread_message(
            &id,
            "user",
            None,
            &settings.user_name,
            None,
            None,
            None,
            prompt,
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_ids = technical_lead_target_for_thread(&state.db, &thread);
    let mut workflow_tasks_changed = false;
    if let Some(mut wf) = thread.workflow.clone() {
        if !wf.tasks.is_empty() {
            let all_bots = state.db.list_bots().unwrap_or_default();
            if let Some(lead_bot) = target_ids
                .first()
                .and_then(|tid| all_bots.iter().find(|b| &b.id == tid))
                .or_else(|| all_bots.first())
            {
                let prev_tasks = wf.tasks.clone();
                orchestrator::advance_workflow_tasks_for_turn(
                    &mut wf.tasks,
                    lead_bot,
                    "spec_review",
                    "start",
                );
                if wf.tasks != prev_tasks {
                    wf.updated_at = Utc::now().to_rfc3339();
                    let _ = state.db.update_thread_workflow(&id, Some(&wf));
                    workflow_tasks_changed = true;
                }
            }
        }
    }

    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, trigger_msg, vec![], false, target_ids)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    if workflow_tasks_changed {
        let latest_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(thread);
        initial_events.push(ThreadStreamEvent::WorkflowUpdated {
            thread: latest_thread,
        });
    }

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn approve_thread_spec_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ApproveSpecReq>>,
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

    let now = Utc::now().to_rfc3339();
    let mut wf = thread.workflow.clone().ok_or_else(|| {
        err_resp(
            StatusCode::BAD_REQUEST,
            "Thread does not have a workflow specification to approve.".into(),
        )
    })?;
    if wf.stage != "spec_review" {
        return Err(err_resp(
            StatusCode::CONFLICT,
            format!(
                "Cannot approve specification from workflow stage '{}' (expected 'spec_review').",
                wf.stage
            ),
        ));
    }
    if let Some(sm) = req.spec_markdown.filter(|s| !s.trim().is_empty()) {
        wf.spec_markdown = sm;
    }
    if wf.spec_markdown.trim().is_empty() {
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            "Specification markdown cannot be empty before approving.".into(),
        ));
    }
    wf.stage = "implementing".to_string();
    wf.spec_approved_at = Some(now.clone());
    if !wf.tasks.is_empty() {
        let all_bots = state.db.list_bots().unwrap_or_default();
        let lead_ids = technical_lead_target_for_thread(&state.db, &thread);
        if let Some(lead_bot) = lead_ids
            .first()
            .and_then(|tid| all_bots.iter().find(|b| &b.id == tid))
            .or_else(|| all_bots.first())
        {
            orchestrator::advance_workflow_tasks_for_turn(
                &mut wf.tasks,
                lead_bot,
                "implementing",
                "start",
            );
        }
    }
    wf.updated_at = now;

    let (updated_thread, added_participants) = if req.apply_recommended_team.unwrap_or(true) {
        apply_recommended_participants(&state.db, &thread, &mut wf)
    } else {
        let updated = state
            .db
            .update_thread_workflow(&id, Some(&wf))
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .unwrap_or(thread);
        (updated, Vec::new())
    };

    let approved_msg = state
        .db
        .insert_thread_message(
            &id,
            "user",
            None,
            &settings.user_name,
            None,
            None,
            None,
            "Spec approved — proceed with autonomous implementation and report blockers as Action Cards if needed.",
            wf.spec_message_id.clone(),
            vec![],
            vec![],
            Some(json!({
                "kind": "spec_approved",
                "goal": wf.goal,
                "spec_message_id": wf.spec_message_id,
                "recommended_team_name": wf.recommended_team_name,
                "recommended_bot_names": wf.recommended_bot_names,
            })),
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_ids = technical_lead_target_for_thread(&state.db, &updated_thread);
    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, approved_msg, vec![], false, target_ids)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let latest_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(updated_thread);
    for p in added_participants {
        initial_events.push(ThreadStreamEvent::ParticipantAdded {
            participant: p,
            thread: latest_thread.clone(),
        });
    }
    initial_events.push(ThreadStreamEvent::WorkflowUpdated {
        thread: latest_thread,
    });

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn start_implementing_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<ApproveSpecReq>>,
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

    let now = Utc::now().to_rfc3339();
    let mut wf = thread.workflow.clone().ok_or_else(|| {
        err_resp(
            StatusCode::BAD_REQUEST,
            "Thread does not have a workflow to start implementing.".into(),
        )
    })?;
    if wf.stage == "implementing" || wf.stage == "done" {
        return Err(err_resp(
            StatusCode::CONFLICT,
            format!(
                "Cannot start implementing from workflow stage '{}'.",
                wf.stage
            ),
        ));
    }

    wf.stage = "implementing".to_string();
    if !wf.tasks.is_empty() {
        let all_bots = state.db.list_bots().unwrap_or_default();
        let lead_ids = technical_lead_target_for_thread(&state.db, &thread);
        if let Some(lead_bot) = lead_ids
            .first()
            .and_then(|tid| all_bots.iter().find(|b| &b.id == tid))
            .or_else(|| all_bots.first())
        {
            orchestrator::advance_workflow_tasks_for_turn(
                &mut wf.tasks,
                lead_bot,
                "implementing",
                "start",
            );
        }
    }
    wf.updated_at = now;

    let (updated_thread, added_participants) = if req.apply_recommended_team.unwrap_or(true) {
        apply_recommended_participants(&state.db, &thread, &mut wf)
    } else {
        let updated = state
            .db
            .update_thread_workflow(&id, Some(&wf))
            .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
            .unwrap_or(thread);
        (updated, Vec::new())
    };

    // Evict prior ACP sessions so implementation begins in a fresh context seeded with
    // Clankers' structured goal and settled ThreadDecisions.
    let _ = integrations::evict_acp_sessions_by_scope_prefix(&format!("thread:{id}:")).await;

    let settled_decisions_count = state
        .db
        .list_thread_decisions(&id, None)
        .unwrap_or_default()
        .iter()
        .filter(|d| d.status == "resolved")
        .count();

    let trigger_content = if settled_decisions_count > 0 {
        let noun = if settled_decisions_count == 1 {
            "decision"
        } else {
            "decisions"
        };
        format!(
            "Start implementing directly using the {settled_decisions_count} settled {noun} (no formal spec required) — proceed with autonomous implementation and report blockers as Action Cards if needed."
        )
    } else {
        "Start implementing directly (no formal spec required) — proceed with autonomous implementation and report blockers as Action Cards if needed.".to_string()
    };

    let trigger_msg = state
        .db
        .insert_thread_message(
            &id,
            "user",
            None,
            &settings.user_name,
            None,
            None,
            None,
            &trigger_content,
            None,
            vec![],
            vec![],
            Some(json!({
                "kind": "implementation_started",
                "goal": wf.goal,
                "settled_decisions_count": settled_decisions_count,
                "skipped_spec_review": true,
                "recommended_team_name": wf.recommended_team_name,
                "recommended_bot_names": wf.recommended_bot_names,
            })),
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_ids = technical_lead_target_for_thread(&state.db, &updated_thread);
    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, trigger_msg, vec![], false, target_ids)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let latest_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(updated_thread);
    for p in added_participants {
        initial_events.push(ThreadStreamEvent::ParticipantAdded {
            participant: p,
            thread: latest_thread.clone(),
        });
    }
    initial_events.push(ThreadStreamEvent::WorkflowUpdated {
        thread: latest_thread,
    });

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn request_spec_changes_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RequestSpecChangesReq>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let feedback = req.feedback.trim();
    if feedback.is_empty() {
        return Err(err_resp(StatusCode::BAD_REQUEST, "Feedback cannot be empty".into()));
    }
    let mut thread = state
        .db
        .get_thread(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Thread not found".into()))?;
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    if let Some(mut wf) = thread.workflow.clone() {
        wf.stage = "spec_review".to_string();
        wf.spec_approved_at = None;
        wf.updated_at = Utc::now().to_rfc3339();
        if let Ok(Some(updated)) = state.db.update_thread_workflow(&id, Some(&wf)) {
            thread = updated;
        }
    }

    let prompt = format!(
        "Please revise the specification based on this feedback and output the updated complete version in a ```spec-draft ... ``` block:\n\n{}",
        feedback
    );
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
            &prompt,
            thread.workflow.as_ref().and_then(|w| w.spec_message_id.clone()),
            vec![],
            vec![],
            None,
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_ids = technical_lead_target_for_thread(&state.db, &thread);
    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, user_msg, vec![], false, target_ids)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;
    initial_events.push(ThreadStreamEvent::WorkflowUpdated { thread });

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

async fn resume_thread_workflow_stream(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Response> {
    let thread = state
        .db
        .get_thread(&id)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .ok_or_else(|| err_resp(StatusCode::NOT_FOUND, "Thread not found".into()))?;
    match thread.workflow.as_ref() {
        Some(wf) if wf.stage == "implementing" => {}
        Some(wf) => {
            return Err(err_resp(
                StatusCode::CONFLICT,
                format!(
                    "Thread workflow cannot be resumed from stage '{}' (expected 'implementing').",
                    wf.stage
                ),
            ));
        }
        None => {
            return Err(err_resp(
                StatusCode::BAD_REQUEST,
                "Thread does not have an active implementing workflow to resume.".into(),
            ));
        }
    }
    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let decisions = state
        .db
        .list_thread_decisions(&id, None)
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let open_count = decisions.iter().filter(|d| d.status != "resolved").count();
    if open_count > 0 {
        let noun = if open_count == 1 {
            "decision"
        } else {
            "decisions"
        };
        let verb = if open_count == 1 { "needs" } else { "need" };
        return Err(err_resp(
            StatusCode::BAD_REQUEST,
            format!("{open_count} open {noun} still {verb} input before resuming."),
        ));
    }

    let settled_summary: Vec<String> = decisions
        .iter()
        .filter(|d| d.status == "resolved")
        .map(|d| {
            let res = if d.resolution.trim().is_empty() {
                "Resolved".to_string()
            } else {
                d.resolution.trim().to_string()
            };
            format!("- {}: {}", d.title, res)
        })
        .collect();

    let prompt = if settled_summary.is_empty() {
        "All open decisions have been resolved by the user. Continue executing the plan using the settled decisions above.".to_string()
    } else {
        format!(
            "All open decisions have been resolved by the user. Continue executing the plan using the settled decisions:\n{}",
            settled_summary.join("\n")
        )
    };

    let resume_msg = state
        .db
        .insert_thread_message(
            &id,
            "user",
            None,
            &settings.user_name,
            None,
            None,
            None,
            &prompt,
            None,
            vec![],
            vec![],
            Some(json!({ "kind": "workflow_resume" })),
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let target_ids = technical_lead_target_for_thread(&state.db, &thread);
    let (run_rx, initial_events) = state
        .runs
        .start_thread_run(&id, resume_msg, vec![], false, target_ids)
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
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
    let volatile_ctx = build_thread_volatile_context(&state.db, &thread);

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
            volatile_ctx,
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
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

pub(crate) fn build_thread_volatile_context(db: &Database, thread: &Thread) -> Option<String> {
    if thread.parent_thread_id.is_some() || thread.decision_id.is_some() {
        return None;
    }
    let teams = db.list_teams().unwrap_or_default();
    let bots = db.list_bots().unwrap_or_default();
    let decisions = db.list_thread_decisions(&thread.id, None).unwrap_or_default();
    let wf_ctx = orchestrator::build_workflow_prompt_context(thread, &teams, &bots, &decisions);
    if wf_ctx.trim().is_empty() {
        None
    } else {
        Some(wf_ctx)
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
    let runs = state.runs.clone();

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
            let (content, tref, created_thread) = runs
                .apply_chief_thread_plan(
                    &bot,
                    origin_msg_id,
                    &full_text,
                    &workspace_bots,
                )
                .await;
            if let Some(refreshed) = created_thread {
                let _ = tx
                    .send(send_ev(StreamEvent::ThreadCreated { thread: refreshed }))
                    .await;
            }
            (content, tref)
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
    match computer::get_computer_state_async(&state.db, &bot, &settings).await {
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
    match computer::read_computer_file_for_bot(&bot, &settings, &q.path).await {
        Ok(res) => Json(res).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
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
    match computer::get_computer_state_async(&state.db, &updated_bot, &settings).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_cloud_computer_status(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match computer::get_cloud_status(&state.db, &settings).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn start_cloud_computer(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match computer::start_cloud_computer(&state.db, &settings).await {
        Ok(res) => Json(res).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn stop_cloud_computer(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match computer::stop_cloud_computer(&state.db, &settings).await {
        Ok(res) => Json(res).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

async fn test_cloud_computer(State(state): State<AppState>) -> Response {
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let res = computer::test_cloud_computer(&settings).await;
    Json(res).into_response()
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

async fn analyze_teach_media_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<crate::teach::AnalyzeTeachMediaReq>,
) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    let settings = match state.db.get_settings() {
        Ok(s) => s,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let configured_key = (!settings.gemini_api_key.trim().is_empty())
        .then_some(settings.gemini_api_key.as_str());
    let configured_model = (!settings.gemini_teach_model.trim().is_empty())
        .then_some(settings.gemini_teach_model.as_str());
    match crate::teach::analyze_teach_media(req, configured_key, configured_model).await {
        Ok(res) => Json(res).into_response(),
        Err((status, msg)) => err_resp(status, msg),
    }
}

// ============================================================================
// Self-Learning Bot Lessons Endpoints
// ============================================================================

#[derive(Deserialize, Default)]
struct ListLessonsQuery {
    bot_id: Option<String>,
    project_id: Option<String>,
}

async fn list_lessons_route(
    State(state): State<AppState>,
    Query(q): Query<ListLessonsQuery>,
) -> Response {
    match state
        .db
        .list_lessons_filtered(q.bot_id.as_deref(), q.project_id.as_deref())
    {
        Ok(lessons) => Json(lessons).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize, Default)]
struct EvalSummaryQuery {
    project_id: Option<String>,
}

async fn get_eval_summary_route(
    State(state): State<AppState>,
    Query(q): Query<EvalSummaryQuery>,
) -> Response {
    match state.db.compute_eval_summary(q.project_id.as_deref()) {
        Ok(Some(summary)) => Json(summary).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Project not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_lesson_route(
    State(state): State<AppState>,
    Json(req): Json<crate::feedback::CreateLessonReq>,
) -> Response {
    match state.db.create_lesson(req) {
        Ok(lesson) => (StatusCode::CREATED, Json(lesson)).into_response(),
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

async fn update_lesson_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<crate::feedback::UpdateLessonReq>,
) -> Response {
    match state.db.update_lesson(&id, req) {
        Ok(Some(lesson)) => Json(lesson).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Lesson not found".into()),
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

async fn delete_lesson_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_lesson(&id) {
        Ok(true) => Json(json!({ "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Lesson not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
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
        Ok(mut updates) => {
            updates.active_runs = state.runs.list_active_summaries().await;
            Json(updates).into_response()
        }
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

const MAX_WORKSPACE_FILE_BYTES: usize = 512 * 1024;

#[derive(Deserialize, Default)]
struct WorkspaceFileQuery {
    path: String,
    scope_type: Option<String>,
    scope_id: Option<String>,
    root: Option<String>,
}

#[derive(serde::Serialize)]
struct WorkspaceFileContentResponse {
    path: String,
    rel_path: String,
    name: String,
    root: String,
    language: String,
    content: String,
    line_count: usize,
    size: u64,
    truncated: bool,
}

#[derive(Deserialize, Default)]
struct LspStatusQuery {
    path: String,
    root: Option<String>,
    scope_type: Option<String>,
    scope_id: Option<String>,
}

#[derive(Deserialize)]
struct LspFileReq {
    path: String,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    scope_type: Option<String>,
    #[serde(default)]
    scope_id: Option<String>,
}

#[derive(Deserialize)]
struct LspPositionReq {
    path: String,
    line: u32,
    character: u32,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    scope_type: Option<String>,
    #[serde(default)]
    scope_id: Option<String>,
}

fn collect_allowed_workspace_roots_for_viewer(
    db: &Database,
    scope_type: Option<&str>,
    scope_id: Option<&str>,
) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();

    let mut push_dir = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let p = std::path::Path::new(trimmed);
        if !p.is_dir() {
            return;
        }
        if let Ok(canon) = std::fs::canonicalize(p) {
            if seen.insert(canon.clone()) {
                roots.push(canon);
            }
        }
    };

    // 1. Active scope roots first (highest priority when resolving relative paths)
    if let Some(st) = scope_type
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "global")
    {
        for r in artifacts::resolve_allowed_workspace_roots(db, st, scope_id) {
            push_dir(&r.path);
        }
    }

    // 2. Global roots: projects table, settings.antigravity_working_dir, bots' working_dir
    for r in artifacts::resolve_allowed_workspace_roots(db, "global", None) {
        push_dir(&r.path);
    }

    // 3. Threads' acp_working_dir
    if let Ok(threads) = db.list_threads() {
        for t in threads {
            if let Some(ref dir) = t.acp_working_dir {
                push_dir(dir);
            }
        }
    }

    // 4. Current git workspace root
    if let Some(git_root) = pr_guide::current_git_workspace_root() {
        push_dir(&git_root.to_string_lossy());
    }

    // 5. ~/.clankers/
    if let Some(home) = dirs::home_dir() {
        let clankers_dir = home.join(".clankers");
        push_dir(&clankers_dir.to_string_lossy());
    }

    roots
}

fn lexical_normalize_path(path: &std::path::Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn is_nonexistent_abs_path_inside_roots(
    abs_path: &std::path::Path,
    allowed_roots: &[PathBuf],
) -> bool {
    let normalized = lexical_normalize_path(abs_path);
    let mut cur = normalized.as_path();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if cur.exists() {
            if let Ok(mut canon) = std::fs::canonicalize(cur) {
                for seg in tail.into_iter().rev() {
                    canon.push(seg);
                }
                return allowed_roots.iter().any(|r| canon.starts_with(r));
            }
            return false;
        }
        let Some(name) = cur.file_name() else {
            return false;
        };
        tail.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return false;
        };
        cur = parent;
    }
}

fn resolve_workspace_viewer_file(
    db: &Database,
    raw_path: &str,
    scope_type: Option<&str>,
    scope_id: Option<&str>,
    explicit_root: Option<&str>,
) -> Result<(PathBuf, PathBuf), (StatusCode, String)> {
    use std::path::Component;

    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "File path cannot be empty".into()));
    }
    if trimmed.contains('\0') {
        return Err((StatusCode::BAD_REQUEST, "Invalid file path".into()));
    }

    let allowed_roots = collect_allowed_workspace_roots_for_viewer(db, scope_type, scope_id);
    if allowed_roots.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            "No allowed workspace roots configured".into(),
        ));
    }

    let preferred_root: Option<PathBuf> = match explicit_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_root) => {
            let Ok(canon_root) = std::fs::canonicalize(raw_root) else {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Access denied: requested root is outside allowed workspace roots".into(),
                ));
            };
            if !canon_root.is_dir()
                || !allowed_roots.iter().any(|r| canon_root.starts_with(r))
            {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Access denied: requested root is outside allowed workspace roots".into(),
                ));
            }
            Some(canon_root)
        }
        None => None,
    };

    let p = std::path::Path::new(trimmed);
    let (canon_target, matched_root) = if p.is_absolute() {
        match std::fs::canonicalize(p) {
            Ok(canon_target) => {
                let matched = preferred_root
                    .as_ref()
                    .filter(|r| canon_target.starts_with(r))
                    .cloned()
                    .or_else(|| {
                        allowed_roots
                            .iter()
                            .filter(|r| canon_target.starts_with(r))
                            .max_by_key(|r| r.as_os_str().len())
                            .cloned()
                    });
                match matched {
                    Some(root) => (canon_target, root),
                    None => {
                        return Err((
                            StatusCode::FORBIDDEN,
                            "Access denied: path is outside allowed workspace roots".into(),
                        ));
                    }
                }
            }
            Err(_) => {
                if is_nonexistent_abs_path_inside_roots(p, &allowed_roots) {
                    return Err((StatusCode::NOT_FOUND, "File not found".into()));
                }
                return Err((
                    StatusCode::FORBIDDEN,
                    "Access denied: path is outside allowed workspace roots".into(),
                ));
            }
        }
    } else {
        let candidate_roots: Vec<PathBuf> = match preferred_root {
            Some(ref r) => vec![r.clone()],
            None => allowed_roots.clone(),
        };
        let mut found: Option<(PathBuf, PathBuf)> = None;
        let mut saw_outside = false;

        for root in &candidate_roots {
            let candidate = root.join(p);
            if let Ok(canon_target) = std::fs::canonicalize(&candidate) {
                if canon_target.starts_with(root) {
                    found = Some((canon_target, root.clone()));
                    break;
                } else {
                    saw_outside = true;
                }
            }
        }

        match found {
            Some(pair) => pair,
            None => {
                if saw_outside
                    || p.components().any(|c| {
                        matches!(
                            c,
                            Component::ParentDir | Component::RootDir | Component::Prefix(_)
                        )
                    })
                {
                    return Err((
                        StatusCode::FORBIDDEN,
                        "Access denied: path escapes allowed workspace roots".into(),
                    ));
                }
                return Err((StatusCode::NOT_FOUND, "File not found".into()));
            }
        }
    };

    if !canon_target.is_file() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Path is a directory, not a file".into(),
        ));
    }

    Ok((canon_target, matched_root))
}

async fn get_workspace_file_route(
    State(state): State<AppState>,
    Query(q): Query<WorkspaceFileQuery>,
) -> Response {
    let (canon_target, matched_root) = match resolve_workspace_viewer_file(
        &state.db,
        &q.path,
        q.scope_type.as_deref(),
        q.scope_id.as_deref(),
        q.root.as_deref(),
    ) {
        Ok(pair) => pair,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let meta = match std::fs::metadata(&canon_target) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let size = meta.len();

    let mut file = match std::fs::File::open(&canon_target) {
        Ok(f) => f,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };

    let mut buf = Vec::with_capacity((size as usize).min(MAX_WORKSPACE_FILE_BYTES + 1));
    let mut limited = std::io::Read::take(&mut file, (MAX_WORKSPACE_FILE_BYTES + 1) as u64);
    if let Err(e) = std::io::Read::read_to_end(&mut limited, &mut buf) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }

    let truncated = buf.len() > MAX_WORKSPACE_FILE_BYTES || size as usize > MAX_WORKSPACE_FILE_BYTES;
    if buf.len() > MAX_WORKSPACE_FILE_BYTES {
        buf.truncate(MAX_WORKSPACE_FILE_BYTES);
    }

    let content = String::from_utf8_lossy(&buf).into_owned();
    let line_count = if content.is_empty() {
        0
    } else {
        content.lines().count()
    };
    let language = lsp::detect_language(&canon_target).to_string();
    let rel_path = canon_target
        .strip_prefix(&matched_root)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| canon_target.to_string_lossy().to_string());
    let name = canon_target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    Json(WorkspaceFileContentResponse {
        path: canon_target.to_string_lossy().to_string(),
        rel_path,
        name,
        root: matched_root.to_string_lossy().to_string(),
        language,
        content,
        line_count,
        size,
        truncated,
    })
    .into_response()
}

async fn get_lsp_status_route(
    State(state): State<AppState>,
    Query(q): Query<LspStatusQuery>,
) -> Response {
    let (canon_target, matched_root) = match resolve_workspace_viewer_file(
        &state.db,
        &q.path,
        q.scope_type.as_deref(),
        q.scope_id.as_deref(),
        q.root.as_deref(),
    ) {
        Ok(pair) => pair,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let status = lsp::get_status(&canon_target, Some(&matched_root));
    Json(status).into_response()
}

async fn post_lsp_symbols_route(
    State(state): State<AppState>,
    Json(req): Json<LspFileReq>,
) -> Response {
    let (canon_target, matched_root) = match resolve_workspace_viewer_file(
        &state.db,
        &req.path,
        req.scope_type.as_deref(),
        req.scope_id.as_deref(),
        req.root.as_deref(),
    ) {
        Ok(pair) => pair,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let resp = lsp::get_symbols(&canon_target, Some(&matched_root)).await;
    Json(resp).into_response()
}

async fn post_lsp_hover_route(
    State(state): State<AppState>,
    Json(req): Json<LspPositionReq>,
) -> Response {
    let (canon_target, matched_root) = match resolve_workspace_viewer_file(
        &state.db,
        &req.path,
        req.scope_type.as_deref(),
        req.scope_id.as_deref(),
        req.root.as_deref(),
    ) {
        Ok(pair) => pair,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let resp = lsp::get_hover(&canon_target, req.line, req.character, Some(&matched_root)).await;
    Json(resp).into_response()
}

async fn post_lsp_definition_route(
    State(state): State<AppState>,
    Json(req): Json<LspPositionReq>,
) -> Response {
    let (canon_target, matched_root) = match resolve_workspace_viewer_file(
        &state.db,
        &req.path,
        req.scope_type.as_deref(),
        req.scope_id.as_deref(),
        req.root.as_deref(),
    ) {
        Ok(pair) => pair,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let resp =
        lsp::get_definition(&canon_target, req.line, req.character, Some(&matched_root)).await;
    Json(resp).into_response()
}

async fn post_lsp_diagnostics_route(
    State(state): State<AppState>,
    Json(req): Json<LspFileReq>,
) -> Response {
    let (canon_target, matched_root) = match resolve_workspace_viewer_file(
        &state.db,
        &req.path,
        req.scope_type.as_deref(),
        req.scope_id.as_deref(),
        req.root.as_deref(),
    ) {
        Ok(pair) => pair,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let resp = lsp::get_diagnostics(&canon_target, Some(&matched_root)).await;
    Json(resp).into_response()
}

#[derive(Deserialize, Default)]
struct PrGuideQuery {
    scope_type: Option<String>,
    scope_id: Option<String>,
    root: Option<String>,
    mode: Option<String>,
}

async fn get_workspace_pr_guide_route(
    State(state): State<AppState>,
    Query(q): Query<PrGuideQuery>,
) -> Response {
    let db = state.db.clone();
    let scope_type = q.scope_type.unwrap_or_else(|| "global".to_string());
    let scope_id = q.scope_id;
    let root = q.root;
    let mode = q.mode;
    match tokio::task::spawn_blocking(move || {
        pr_guide::build_pr_guide(
            &db,
            &scope_type,
            scope_id.as_deref(),
            root.as_deref(),
            mode.as_deref(),
        )
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err((status, msg))) => err_resp(status, msg),
        Err(e) => err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Guide task failed: {e}"),
        ),
    }
}

#[derive(Deserialize)]
struct GuideReviewReq {
    scope_type: Option<String>,
    scope_id: Option<String>,
    #[serde(alias = "root")]
    repo_root: Option<String>,
    path: Option<String>,
    update_id: Option<String>,
    reviewed: bool,
}

async fn post_workspace_guide_review_route(
    State(state): State<AppState>,
    Json(req): Json<GuideReviewReq>,
) -> Response {
    let clean_path = match req.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => match pr_guide::validate_repo_relative_path(raw) {
            Ok(p) => Some(p),
            Err((status, msg)) => return err_resp(status, msg),
        },
        None => None,
    };
    let clean_update_id = req
        .update_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if clean_path.is_none() && clean_update_id.is_none() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Provide at least one of 'path' or 'update_id'.".into(),
        );
    }

    let db = state.db.clone();
    let scope_type = req
        .scope_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("global")
        .to_string();
    let scope_id = req.scope_id;
    let repo_root = req.repo_root;
    let reviewed = req.reviewed;

    match tokio::task::spawn_blocking(move || {
        let Some(repo_name) = pr_guide::resolve_guide_repo_name(
            &db,
            &scope_type,
            scope_id.as_deref(),
            repo_root.as_deref(),
        )? else {
            return Err((
                StatusCode::BAD_REQUEST,
                "No git repository is available for this Guide.".to_string(),
            ));
        };
        let thread_slug = if scope_type == "thread" {
            scope_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|tid| db.get_thread(tid).ok().flatten())
                .map(|t| t.slug)
        } else {
            None
        };

        let mut doc = guide_store::update_guide_review_state(
            &repo_name,
            &scope_type,
            scope_id.as_deref(),
            thread_slug.as_deref(),
            clean_path.as_deref(),
            clean_update_id.as_deref(),
            reviewed,
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

        if doc.is_none() {
            let _ = pr_guide::build_pr_guide(
                &db,
                &scope_type,
                scope_id.as_deref(),
                repo_root.as_deref(),
                Some("auto"),
            );
            doc = guide_store::update_guide_review_state(
                &repo_name,
                &scope_type,
                scope_id.as_deref(),
                thread_slug.as_deref(),
                clean_path.as_deref(),
                clean_update_id.as_deref(),
                reviewed,
            )
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        }

        Ok::<_, (StatusCode, String)>(doc)
    })
    .await
    {
        Ok(Ok(guide_doc)) => Json(json!({ "ok": true, "guide_doc": guide_doc })).into_response(),
        Ok(Err((status, msg))) => err_resp(status, msg),
        Err(e) => err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Guide review task failed: {e}"),
        ),
    }
}

#[derive(Deserialize, Default)]
struct PrGuideDiffQuery {
    scope_type: Option<String>,
    scope_id: Option<String>,
    root: Option<String>,
    mode: Option<String>,
    path: Option<String>,
}

async fn get_workspace_pr_guide_diff_route(
    State(state): State<AppState>,
    Query(q): Query<PrGuideDiffQuery>,
) -> Response {
    let db = state.db.clone();
    let scope_type = q.scope_type.unwrap_or_else(|| "global".to_string());
    let scope_id = q.scope_id;
    let root = q.root;
    let mode = q.mode;
    let path = q.path.unwrap_or_default();
    match tokio::task::spawn_blocking(move || {
        pr_guide::get_file_diff(
            &db,
            &scope_type,
            scope_id.as_deref(),
            root.as_deref(),
            mode.as_deref(),
            &path,
        )
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err((status, msg))) => err_resp(status, msg),
        Err(e) => err_resp(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Guide diff task failed: {e}"),
        ),
    }
}

#[derive(Deserialize, Clone)]
struct PrGuideQaTurn {
    question: String,
    answer: String,
}

#[derive(Deserialize)]
struct PrGuideAskReq {
    scope_type: Option<String>,
    scope_id: Option<String>,
    root: Option<String>,
    mode: Option<String>,
    path: String,
    side: Option<String>,
    line: Option<u32>,
    code_snippet: Option<String>,
    hunk_diff: Option<String>,
    question: String,
    history: Option<Vec<PrGuideQaTurn>>,
}

const PR_GUIDE_ASK_SYSTEM_PROMPT: &str = "\
You are a read-only code review explainer helping a reviewer understand a specific change in a Guide.\n\
Rules:\n\
- Answer the reviewer's question clearly and concisely (2-6 short sentences or crisp bullets) using the diff, symbol context, and thread feature goal provided.\n\
- NEVER modify, write, or delete files, and NEVER run mutating commands.\n\
- Cite exact symbols, conditions, or line numbers when helpful.\n\
- If something cannot be confirmed from the provided diff/workspace, say so directly rather than guessing.";

fn truncate_str_chars(raw: &str, max_bytes: usize) -> &str {
    if raw.len() <= max_bytes {
        return raw;
    }
    let mut cut = max_bytes;
    while cut > 0 && !raw.is_char_boundary(cut) {
        cut -= 1;
    }
    &raw[..cut]
}

fn build_pr_guide_ask_prompt(
    thread_ctx: Option<&Thread>,
    path: &str,
    side: &str,
    line: u32,
    code_snippet: Option<&str>,
    hunk_diff: Option<&str>,
    file_diff: &str,
    history: &[PrGuideQaTurn],
    question: &str,
) -> String {
    let mut out = String::new();
    if let Some(t) = thread_ctx {
        out.push_str(&format!("Thread: #{} ({})\n", t.slug, t.title));
        if let Some(ref wf) = t.workflow {
            if !wf.goal.trim().is_empty() {
                out.push_str(&format!("Feature Goal: {}\n", wf.goal.trim()));
            }
            if !wf.spec_markdown.trim().is_empty() {
                let spec_slice = truncate_str_chars(wf.spec_markdown.trim(), 2000);
                out.push_str(&format!("Spec Context:\n{spec_slice}\n"));
            }
        } else if !t.topic.trim().is_empty() {
            out.push_str(&format!("Topic: {}\n", t.topic.trim()));
        }
        out.push('\n');
    }

    if line > 0 {
        out.push_str(&format!("File: {path} (Line {line}, {side} side)\n"));
    } else {
        out.push_str(&format!("File: {path} (file-level question)\n"));
    }
    if let Some(snip) = code_snippet.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("Focused Line: `{snip}`\n"));
    }

    if let Some(hunk) = hunk_diff.map(str::trim).filter(|s| !s.is_empty()) {
        let hunk_slice = truncate_str_chars(hunk, 8000);
        out.push_str(&format!("\nFocused Hunk Diff:\n```diff\n{hunk_slice}\n```\n"));
    }
    if !file_diff.trim().is_empty() {
        let file_slice = truncate_str_chars(file_diff.trim(), 12000);
        if hunk_diff.map(str::trim).is_none_or(|h| h != file_slice) {
            out.push_str(&format!("\nFile Diff Context:\n```diff\n{file_slice}\n```\n"));
        }
    }

    if !history.is_empty() {
        out.push_str("\nPrevious Q&A on this location:\n");
        let start = history.len().saturating_sub(6);
        for (idx, turn) in history[start..].iter().enumerate() {
            out.push_str(&format!(
                "Q{}: {}\nA{}: {}\n",
                idx + 1,
                turn.question.trim(),
                idx + 1,
                turn.answer.trim()
            ));
        }
    }

    out.push_str(&format!("\nReviewer Question:\n{}\n", question.trim()));
    out
}

async fn ask_pr_guide_question_route(
    State(state): State<AppState>,
    Json(req): Json<PrGuideAskReq>,
) -> Response {
    let question = req.question.trim().to_string();
    if question.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Question cannot be empty.".into());
    }

    let clean_path = match pr_guide::validate_repo_relative_path(&req.path) {
        Ok(p) => p,
        Err((status, msg)) => return err_resp(status, msg),
    };

    let scope_type = req
        .scope_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("global")
        .to_string();
    let scope_id = req.scope_id.clone();
    let requested_root = req.root.clone();
    let mode = req.mode.clone();
    let side = if req.side.as_deref() == Some("old") {
        "old".to_string()
    } else {
        "new".to_string()
    };
    let line = req.line.unwrap_or(0);
    let db = state.db.clone();
    let path_for_diff = clean_path.clone();

    let ctx_res = tokio::task::spawn_blocking(move || {
        let diff_resp = pr_guide::get_file_diff(
            &db,
            &scope_type,
            scope_id.as_deref(),
            requested_root.as_deref(),
            mode.as_deref(),
            &path_for_diff,
        )?;
        let thread = if scope_type == "thread" {
            scope_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|tid| db.get_thread(tid).ok().flatten())
        } else {
            None
        };
        let roots = pr_guide::resolve_pr_guide_roots(&db, &scope_type, scope_id.as_deref());
        let active_root = requested_root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                roots
                    .iter()
                    .find(|r| r.is_git_repo)
                    .map(|r| r.path.clone())
            });
        let settings = db.get_settings().unwrap_or_default();
        Ok::<_, (StatusCode, String)>((diff_resp, thread, active_root, settings))
    })
    .await;

    let (diff_resp, thread_ctx, active_root, settings) = match ctx_res {
        Ok(Ok(v)) => v,
        Ok(Err((status, msg))) => return err_resp(status, msg),
        Err(e) => {
            return err_resp(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Guide ask context failed: {e}"),
            )
        }
    };

    let history = req.history.unwrap_or_default();
    let prompt_content = build_pr_guide_ask_prompt(
        thread_ctx.as_ref(),
        &clean_path,
        &side,
        line,
        req.code_snippet.as_deref(),
        req.hunk_diff.as_deref(),
        &diff_resp.diff,
        &history,
        &question,
    );

    let explainer_bot = Bot {
        id: "bot-pr-explainer".into(),
        name: "Guide Explainer".into(),
        shape: "star".into(),
        color: "#1884fc".into(),
        description: "Read-only change explainer".into(),
        system_prompt: PR_GUIDE_ASK_SYSTEM_PROMPT.into(),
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
        working_dir: active_root,
        antigravity_model: None,
        computer_target: "local".into(),
    };

    let prompt_msg = Message {
        id: format!("pr-ask-{}", uuid::Uuid::new_v4()),
        bot_id: explainer_bot.id.clone(),
        role: "user".into(),
        content: prompt_content,
        reply_to_id: None,
        attachments: vec![],
        card: None,
        reactions: vec![],
        request_id: "pr-guide-ask".into(),
        created_at: Utc::now().to_rfc3339(),
        thread_ref: None,
        artifacts: vec![],
    };

    match llm::generate_complete_reply_with_context(
        explainer_bot,
        vec![prompt_msg],
        vec![],
        settings,
        None,
        vec![],
        None,
    )
    .await
    {
        Ok(raw) => {
            let cleaned = orchestrator::strip_acp_activity_markers(&raw)
                .trim()
                .to_string();
            if cleaned.is_empty() {
                return err_resp(
                    StatusCode::BAD_GATEWAY,
                    "No answer returned by the model.".into(),
                );
            }
            Json(json!({
                "answer": cleaned,
                "path": clean_path,
                "line": line
            }))
            .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, format!("Failed to answer question: {e}")),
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

async fn read_preview_file_bounded(path: &std::path::Path) -> Result<Vec<u8>, (StatusCode, String)> {
    let meta = tokio::fs::metadata(path)
        .await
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
    tokio::fs::read(path)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("read failed: {e}")))
}

async fn serve_preview_impl(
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
            let bytes = match read_preview_file_bounded(&asset).await {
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
            let bytes = match read_preview_file_bounded(&canon_file).await {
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
    serve_preview_impl(&state, &token, None, false).await
}

async fn serve_preview_dir_index(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Response {
    serve_preview_impl(&state, &token, None, true).await
}

async fn serve_preview_subpath(
    State(state): State<AppState>,
    Path((token, subpath)): Path<(String, String)>,
) -> Response {
    serve_preview_impl(&state, &token, Some(&subpath), true).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
    async fn test_teach_analyze_route_missing_bot_and_missing_key() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };

        let sample_req = crate::teach::AnalyzeTeachMediaReq {
            filename: "demo.mp4".into(),
            mime_type: "video/mp4".into(),
            base64_data: STANDARD.encode(b"fake-video-bytes"),
            hint: Some("Log in and export CSV".into()),
            api_key: None,
            model: None,
            enforce_accessibility: true,
        };

        // 1. Missing bot -> 404
        let resp_missing = analyze_teach_media_route(
            State(state.clone()),
            Path("bot-does-not-exist".into()),
            Json(sample_req.clone()),
        )
        .await;
        assert_eq!(resp_missing.status(), StatusCode::NOT_FOUND);

        // 2. Existing bot, no configured key (if GEMINI_API_KEY env is unset) -> 400
        let bot = db.list_bots().unwrap().remove(0);
        if std::env::var("GEMINI_API_KEY")
            .ok()
            .map(|v| v.trim().is_empty())
            .unwrap_or(true)
        {
            let resp_no_key = analyze_teach_media_route(
                State(state),
                Path(bot.id),
                Json(sample_req),
            )
            .await;
            assert_eq!(resp_no_key.status(), StatusCode::BAD_REQUEST);
        }
    }

    #[tokio::test]
    async fn test_lessons_crud_active_query_and_prompt_injection() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };
        let bots = db.list_bots().unwrap();
        let bot_a = &bots[0];
        let bot_b = &bots[1];

        // 1. Validation: empty lesson -> 400
        let bad_resp = create_lesson_route(
            State(state.clone()),
            Json(crate::feedback::CreateLessonReq {
                bot_id: Some(bot_a.id.clone()),
                polarity: "negative".into(),
                lesson: "   ".into(),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

        // 2. Create global, bot_a, and bot_b lessons
        let global_lesson = db
            .create_lesson(crate::feedback::CreateLessonReq {
                bot_id: None,
                polarity: "positive".into(),
                lesson: "Always cite exact file paths".into(),
                category: "style".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap();
        let bot_a_lesson = db
            .create_lesson(crate::feedback::CreateLessonReq {
                bot_id: Some(bot_a.id.clone()),
                polarity: "negative".into(),
                lesson: "Never dump raw JSON without explaining it".into(),
                category: "formatting".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap();
        let _bot_b_lesson = db
            .create_lesson(crate::feedback::CreateLessonReq {
                bot_id: Some(bot_b.id.clone()),
                polarity: "negative".into(),
                lesson: "Only for bot B".into(),
                enabled: true,
                ..Default::default()
            })
            .unwrap();

        // 3. Active query for bot_a returns bot_a first, then global, and excludes bot_b
        let active_a = db.list_active_lessons_for_bot(&bot_a.id).unwrap();
        assert_eq!(active_a.len(), 2);
        assert_eq!(active_a[0].id, bot_a_lesson.id);
        assert_eq!(active_a[1].id, global_lesson.id);

        // 4. Prompt injection updates system prompt, ACP session key hash, and applied_count
        let settings = db.get_settings().unwrap();
        let base_prompt = llm::resolve_system_prompt(bot_a, &[], &settings, None);
        let key_before = integrations::build_acp_session_key(
            format!("dm:{}", bot_a.id),
            None,
            &base_prompt,
            None,
            &settings,
        );
        let mut enriched_prompt = base_prompt.clone();
        llm::append_active_lessons_for_bot(&mut enriched_prompt, &bot_a.id, Some(&db));
        assert!(enriched_prompt.contains("[DO / Reinforce]"));
        assert!(enriched_prompt.contains("Always cite exact file paths"));
        assert!(enriched_prompt.contains("[AVOID / Fix]"));
        assert!(enriched_prompt.contains("Never dump raw JSON without explaining it"));
        assert!(!enriched_prompt.contains("Only for bot B"));

        let key_after = integrations::build_acp_session_key(
            format!("dm:{}", bot_a.id),
            None,
            &enriched_prompt,
            None,
            &settings,
        );
        assert_ne!(key_before.system_prompt_hash, key_after.system_prompt_hash);

        let after_apply = db.list_active_lessons_for_bot(&bot_a.id).unwrap();
        assert_eq!(after_apply[0].applied_count, 1);
        assert_eq!(after_apply[1].applied_count, 1);

        // 5. Disable bot_a lesson via PATCH route -> excluded from active list
        let patch_resp = update_lesson_route(
            State(state.clone()),
            Path(bot_a_lesson.id.clone()),
            Json(crate::feedback::UpdateLessonReq {
                enabled: Some(false),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(patch_resp.status(), StatusCode::OK);
        let active_after_disable = db.list_active_lessons_for_bot(&bot_a.id).unwrap();
        assert_eq!(active_after_disable.len(), 1);
        assert_eq!(active_after_disable[0].id, global_lesson.id);

        // 6. List via GET route and delete via DELETE route
        let list_resp = list_lessons_route(
            State(state.clone()),
            Query(ListLessonsQuery {
                bot_id: Some(bot_a.id.clone()),
                project_id: None,
            }),
        )
        .await;
        assert_eq!(list_resp.status(), StatusCode::OK);

        let del_resp = delete_lesson_route(
            State(state.clone()),
            Path(bot_a_lesson.id.clone()),
        )
        .await;
        assert_eq!(del_resp.status(), StatusCode::OK);

        let del_missing = delete_lesson_route(
            State(state),
            Path("lesson-missing".into()),
        )
        .await;
        assert_eq!(del_missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_project_scoped_lessons_isolation_and_eval_summary() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };
        let bot = db.list_bots().unwrap().remove(0);

        let dir_a = std::env::temp_dir().join(format!("clankers-eval-proj-a-{}", Uuid::new_v4()));
        let dir_b = std::env::temp_dir().join(format!("clankers-eval-proj-b-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let proj_a = db
            .create_project(CreateProjectReq {
                name: "Alpha Project".into(),
                description: "A".into(),
                path: Some(dir_a.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .unwrap();
        let proj_b = db
            .create_project(CreateProjectReq {
                name: "Beta Project".into(),
                description: "B".into(),
                path: Some(dir_b.to_string_lossy().to_string()),
                color: "#109c5a".into(),
            })
            .unwrap();

        db.create_lesson(crate::feedback::CreateLessonReq {
            bot_id: None,
            project_id: Some(proj_a.id.clone()),
            polarity: "positive".into(),
            lesson: "Alpha-only rule: use Bun scripts".into(),
            enabled: true,
            ..Default::default()
        })
        .unwrap();
        db.create_lesson(crate::feedback::CreateLessonReq {
            bot_id: None,
            project_id: Some(proj_b.id.clone()),
            polarity: "negative".into(),
            lesson: "Beta-only rule: avoid legacy v1 endpoints".into(),
            enabled: true,
            ..Default::default()
        })
        .unwrap();
        db.create_lesson(crate::feedback::CreateLessonReq {
            bot_id: None,
            project_id: None,
            polarity: "positive".into(),
            lesson: "Global workspace rule".into(),
            enabled: true,
            ..Default::default()
        })
        .unwrap();

        // Context for proj_a gets Alpha + Global, NEVER Beta
        let mut sys_a = String::from("Base prompt");
        llm::append_active_lessons_for_context(
            &mut sys_a,
            &bot.id,
            std::slice::from_ref(&proj_a.id),
            Some(&db),
        );
        assert!(sys_a.contains("Alpha-only rule"));
        assert!(sys_a.contains("Global workspace rule"));
        assert!(!sys_a.contains("Beta-only rule"));

        // Context with no project (DM) gets Global ONLY, NEVER Alpha or Beta
        let mut sys_dm = String::from("Base prompt");
        llm::append_active_lessons_for_context(&mut sys_dm, &bot.id, &[], Some(&db));
        assert!(sys_dm.contains("Global workspace rule"));
        assert!(!sys_dm.contains("Alpha-only rule"));
        assert!(!sys_dm.contains("Beta-only rule"));

        // Create a thread + resolved decision under proj_a and verify GET /api/eval/summary
        let thr_a = db
            .create_thread(CreateThreadReq {
                title: "Alpha Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![bot.id.clone()],
                team_ids: vec![],
                project_ids: vec![proj_a.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: Some("Hello Alpha".into()),
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();
        let dec = db
            .create_decision(
                &thr_a.id,
                CreateDecisionReq {
                    title: "Adopt Bun".into(),
                    summary: "Use Bun for scripts".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        db.update_decision(
            &dec.id,
            UpdateDecisionReq {
                status: Some("resolved".into()),
                resolution: Some("Adopted".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let summary_a = db
            .compute_eval_summary(Some(&proj_a.id))
            .unwrap()
            .expect("project A summary");
        assert_eq!(summary_a.total_threads, 1);
        assert_eq!(summary_a.resolved_decisions, 1);
        assert!((summary_a.decision_resolution_rate - 1.0).abs() < 1e-6);
        assert_eq!(summary_a.positive_lessons, 1);
        assert_eq!(summary_a.negative_lessons, 0);

        let resp_ok = get_eval_summary_route(
            State(state.clone()),
            Query(EvalSummaryQuery {
                project_id: Some(proj_a.id.clone()),
            }),
        )
        .await;
        assert_eq!(resp_ok.status(), StatusCode::OK);

        let resp_404 = get_eval_summary_route(
            State(state),
            Query(EvalSummaryQuery {
                project_id: Some("proj-missing".into()),
            }),
        )
        .await;
        assert_eq!(resp_404.status(), StatusCode::NOT_FOUND);

        let _ = fs::remove_dir_all(&dir_a);
        let _ = fs::remove_dir_all(&dir_b);
    }

    #[tokio::test]
    async fn test_resolve_decision_posts_main_thread_card_and_sub_chat_context() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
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
                    ..Default::default()
                },
            )
            .unwrap();

        let (_, sub_thread, _) = db.open_decision_sub_chat(&dec.id).unwrap().unwrap();
        let bot = db.get_bot("bot-tech-lead").unwrap().unwrap();
        let main_ctx = build_thread_bot_context(&db, &bot, &thread).unwrap_or_default();
        assert!(!main_ctx.contains("MAIN THREAD FEED RULES"));
        assert!(!main_ctx.contains("WORKFLOW STAGE"));

        let volatile_ctx = build_thread_volatile_context(&db, &thread)
            .expect("main thread should produce volatile workflow context");
        assert!(volatile_ctx.contains("WORKFLOW STAGE"));
        assert!(build_thread_volatile_context(&db, &sub_thread).is_none());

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
            runs: RunManager::new(db.clone()),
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

    #[tokio::test]
    async fn test_workflow_routes_and_ready_for_spec_signal() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Workflow Route Spec Test".into(),
                slug: None,
                topic: Some("Verify grill -> ready_for_spec signal".into()),
                participant_ids: vec!["bot-tech-lead".into()],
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

        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("grilling".into()),
                goal: Some("Implement RBAC cleanly".into()),
                difficulty: Some("complex".into()),
                risk: Some("high".into()),
                needs_grill: Some(true),
                recommended_bot_ids: Some(vec!["bot-builder".into()]),
                recommended_bot_names: Some(vec!["Builder".into()]),
                ..Default::default()
            }),
        )
        .await;

        let apply_resp = apply_workflow_team(
            State(state.clone()),
            Path(thread.id.clone()),
            axum::body::Bytes::new(),
        )
        .await;
        assert_eq!(apply_resp.status(), StatusCode::OK);
        let apply_bytes = axum::body::to_bytes(apply_resp.into_body(), 65536).await.unwrap();
        let apply_json: serde_json::Value = serde_json::from_slice(&apply_bytes).unwrap();
        assert_eq!(apply_json["thread"]["workflow"]["team_applied"], json!(true));
        assert!(apply_json["thread"]["participants"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["bot_id"] == json!("bot-builder")));

        let d1 = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Role Scope".into(),
                    summary: "Global vs workspace?".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let d2 = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Audit Log".into(),
                    summary: "Sync vs async?".into(),
                    ..Default::default()
                },
            )
            .unwrap();

        let r1 = update_decision(
            State(state.clone()),
            Path(d1.id.clone()),
            Json(UpdateDecisionReq {
                status: Some("resolved".into()),
                resolution: Some("Per-project".into()),
                post_to_main: Some(false),
                ..Default::default()
            }),
        )
        .await;
        let b1 = axum::body::to_bytes(r1.into_body(), 65536).await.unwrap();
        let j1: serde_json::Value = serde_json::from_slice(&b1).unwrap();
        assert_eq!(j1["ready_for_spec"], json!(false));

        let r2 = update_decision(
            State(state),
            Path(d2.id.clone()),
            Json(UpdateDecisionReq {
                status: Some("resolved".into()),
                resolution: Some("Async queue".into()),
                post_to_main: Some(false),
                ..Default::default()
            }),
        )
        .await;
        let b2 = axum::body::to_bytes(r2.into_body(), 65536).await.unwrap();
        let j2: serde_json::Value = serde_json::from_slice(&b2).unwrap();
        assert_eq!(j2["ready_for_spec"], json!(true));
    }

    #[tokio::test]
    async fn test_resume_workflow_stage_and_open_decision_guards() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Resume Guard Test".into(),
                slug: None,
                topic: None,
                participant_ids: vec!["bot-tech-lead".into()],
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

        // No workflow -> 400 Bad Request
        let no_wf_err = resume_thread_workflow_stream(State(state.clone()), Path(thread.id.clone()))
            .await
            .err()
            .expect("missing workflow should fail");
        assert_eq!(no_wf_err.status(), StatusCode::BAD_REQUEST);

        // Non-implementing stage -> 409 Conflict
        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("grilling".into()),
                goal: Some("Test resume guard".into()),
                ..Default::default()
            }),
        )
        .await;
        let wrong_stage_err =
            resume_thread_workflow_stream(State(state.clone()), Path(thread.id.clone()))
                .await
                .err()
                .expect("grilling stage should fail resume");
        assert_eq!(wrong_stage_err.status(), StatusCode::CONFLICT);

        // Implementing stage with open decision -> 400 Bad Request
        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("implementing".into()),
                ..Default::default()
            }),
        )
        .await;
        let _ = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Need Choice".into(),
                    summary: "Option A or B?".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let open_dec_err =
            resume_thread_workflow_stream(State(state.clone()), Path(thread.id.clone()))
                .await
                .err()
                .expect("open decision should block resume");
        assert_eq!(open_dec_err.status(), StatusCode::BAD_REQUEST);
        let open_body = axum::body::to_bytes(open_dec_err.into_body(), 65536)
            .await
            .unwrap();
        let open_json: serde_json::Value = serde_json::from_slice(&open_body).unwrap();
        assert_eq!(
            open_json["error"],
            json!("1 open decision still needs input before resuming.")
        );

        let _ = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Second Choice".into(),
                    summary: "Option C or D?".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let two_dec_err =
            resume_thread_workflow_stream(State(state), Path(thread.id.clone()))
                .await
                .err()
                .expect("two open decisions should block resume");
        assert_eq!(two_dec_err.status(), StatusCode::BAD_REQUEST);
        let two_body = axum::body::to_bytes(two_dec_err.into_body(), 65536)
            .await
            .unwrap();
        let two_json: serde_json::Value = serde_json::from_slice(&two_body).unwrap();
        assert_eq!(
            two_json["error"],
            json!("2 open decisions still need input before resuming.")
        );
    }

    #[tokio::test]
    async fn test_wave_b_workflow_and_crud_validation_guards() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Wave B Guards".into(),
                slug: None,
                topic: None,
                participant_ids: vec!["bot-tech-lead".into()],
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

        // 1. Invalid workflow stage -> 400
        let bad_stage = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("bogus_stage".into()),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(bad_stage.status(), StatusCode::BAD_REQUEST);

        // 2. approve-spec without workflow -> 400
        let no_wf_approve = approve_thread_spec_stream(
            State(state.clone()),
            Path(thread.id.clone()),
            None,
        )
        .await
        .err()
        .expect("approve without workflow should fail");
        assert_eq!(no_wf_approve.status(), StatusCode::BAD_REQUEST);

        // 3. approve-spec from grilling -> 409
        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("grilling".into()),
                recommended_team_id: Some("team-does-not-exist".into()),
                ..Default::default()
            }),
        )
        .await;
        let wrong_stage_approve = approve_thread_spec_stream(
            State(state.clone()),
            Path(thread.id.clone()),
            Some(Json(ApproveSpecReq {
                spec_markdown: Some("# Spec".into()),
                apply_recommended_team: None,
            })),
        )
        .await
        .err()
        .expect("approve in grilling should fail");
        assert_eq!(wrong_stage_approve.status(), StatusCode::CONFLICT);

        // 4. apply-team with nonexistent recommended_team_id -> 404
        let missing_rec_team = apply_workflow_team(
            State(state.clone()),
            Path(thread.id.clone()),
            axum::body::Bytes::new(),
        )
        .await;
        assert_eq!(missing_rec_team.status(), StatusCode::NOT_FOUND);

        // 5. apply-team with explicit nonexistent team_id -> 404
        let missing_explicit_team = apply_workflow_team(
            State(state.clone()),
            Path(thread.id.clone()),
            axum::body::Bytes::from_static(br#"{"team_id":"team-missing"}"#),
        )
        .await;
        assert_eq!(missing_explicit_team.status(), StatusCode::NOT_FOUND);

        // 6. approve-spec in spec_review with empty spec_markdown -> 400
        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("spec_review".into()),
                spec_markdown: Some("   ".into()),
                ..Default::default()
            }),
        )
        .await;
        let empty_spec_approve = approve_thread_spec_stream(
            State(state.clone()),
            Path(thread.id.clone()),
            None,
        )
        .await
        .err()
        .expect("approve with empty spec should fail");
        assert_eq!(empty_spec_approve.status(), StatusCode::BAD_REQUEST);

        // 7. PATCH bot name / thread title whitespace -> 400
        let bad_bot_patch = update_bot(
            State(state.clone()),
            Path("bot-tech-lead".into()),
            Json(UpdateBotReq {
                name: Some("   ".into()),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(bad_bot_patch.status(), StatusCode::BAD_REQUEST);

        let bad_thread_patch = update_thread(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadReq {
                title: Some("   ".into()),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(bad_thread_patch.status(), StatusCode::BAD_REQUEST);

        // 8. Empty payloads for skill, routine, connector, vault -> 400
        let empty_skill = create_skill(
            State(state.clone()),
            Path("bot-tech-lead".into()),
            Json(CreateSkillReq {
                name: "  ".into(),
                description: String::new(),
                instructions: String::new(),
            }),
        )
        .await;
        assert_eq!(empty_skill.status(), StatusCode::BAD_REQUEST);

        let empty_routine = create_routine(
            State(state.clone()),
            Path("bot-tech-lead".into()),
            Json(CreateRoutineReq {
                title: " ".into(),
                schedule_label: String::new(),
                prompt: String::new(),
                enabled: true,
                interval_minutes: 60,
            }),
        )
        .await;
        assert_eq!(empty_routine.status(), StatusCode::BAD_REQUEST);

        let empty_connector = add_bot_connector(
            State(state.clone()),
            Path("bot-tech-lead".into()),
            Json(AddBotConnectorReq {
                app_id: " ".into(),
                name: " ".into(),
                subtitle: String::new(),
                category: String::new(),
                icon_key: String::new(),
            }),
        )
        .await;
        assert_eq!(empty_connector.status(), StatusCode::BAD_REQUEST);

        let empty_vault = create_vault(
            State(state.clone()),
            Json(CreateVaultReq {
                bot_id: None,
                label: " ".into(),
                url: String::new(),
                username: " ".into(),
                password: String::new(),
            }),
        )
        .await;
        assert_eq!(empty_vault.status(), StatusCode::BAD_REQUEST);

        // 9. Unknown bot_ids / participant_ids -> 400
        let bad_team = create_team(
            State(state.clone()),
            Json(CreateTeamReq {
                name: "Ghost Team".into(),
                description: String::new(),
                color: "#1884fc".into(),
                bot_ids: vec!["bot-ghost".into()],
                project_ids: vec![],
                workspace_path: None,
                auto_create_workspace: false,
            }),
        )
        .await;
        assert_eq!(bad_team.status(), StatusCode::BAD_REQUEST);

        let bad_thread = create_thread(
            State(state.clone()),
            Json(CreateThreadReq {
                title: "Ghost Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec!["bot-ghost".into()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            }),
        )
        .await;
        assert_eq!(bad_thread.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_summarize_thread_sanitizes_and_sets_summary_metadata() {
        let db = Database::open_in_memory().unwrap();
        db.patch_settings(PatchSettingsReq {
            antigravity_cli_path: Some("/usr/bin/false".into()),
            ..Default::default()
        })
        .unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Summary Sanitization".into(),
                slug: None,
                topic: Some("Verify clean summary output".into()),
                participant_ids: vec!["bot-builder".into()],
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

        // Prior summary with metadata.kind == "summary"
        db.insert_thread_message(
            &thread.id,
            "system",
            None,
            "Summary",
            None,
            None,
            None,
            "Prior metadata summary should be excluded",
            None,
            vec![],
            vec![],
            Some(json!({ "kind": "summary", "title": "Thread Summary" })),
            false,
        )
        .unwrap();

        // Legacy prior summary without metadata
        db.insert_thread_message(
            &thread.id,
            "system",
            None,
            "Summary",
            None,
            None,
            None,
            "Legacy system summary should be excluded",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();

        // Message that becomes empty after stripping ACP markers
        db.insert_thread_message(
            &thread.id,
            "bot",
            Some("bot-builder".into()),
            "Builder",
            None,
            None,
            None,
            "_[Thinking...]_\n__[Using tool: Read]__",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();

        // Bot message containing ACP markers alongside real content
        db.insert_thread_message(
            &thread.id,
            "bot",
            Some("bot-builder".into()),
            "Builder",
            None,
            None,
            None,
            "_[Thinking...]_\n__[Using tool: Edit]__\nImplemented summary sanitizer.",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();

        // User message
        db.insert_thread_message(
            &thread.id,
            "user",
            None,
            "Alice",
            None,
            None,
            None,
            "Confirming clean markdown card output.",
            None,
            vec![],
            vec![],
            None,
            false,
        )
        .unwrap();

        let msgs = db.list_thread_messages(&thread.id).unwrap();

        // Verify transcript excludes prior summaries & marker-only messages, and strips markers
        let transcript = build_summary_transcript(&msgs);
        assert!(!transcript.contains("Prior metadata summary"));
        assert!(!transcript.contains("Legacy system summary"));
        assert!(!transcript.contains("[Thinking"));
        assert!(!transcript.contains("[Using tool"));
        assert!(transcript.contains("[Builder]: Implemented summary sanitizer."));
        assert!(transcript.contains("[Alice]: Confirming clean markdown card output."));

        // Verify LLM output sanitization + fallback when LLM output is empty after stripping
        let cleaned_llm = finalize_summary_text(
            Some("_[Thinking...]_\n### Status\n\n- Ready to ship.\n__[Using tool: Bash]__"),
            &msgs,
        );
        assert_eq!(cleaned_llm, "### Status\n\n- Ready to ship.");

        let fallback_on_empty_llm =
            finalize_summary_text(Some("_[Thinking...]_\n__[Using tool: Read]__"), &msgs);
        assert!(fallback_on_empty_llm.starts_with("### Highlights\n\n"));
        assert!(fallback_on_empty_llm.contains("- **Builder**: Implemented summary sanitizer."));
        assert!(fallback_on_empty_llm.contains("- **Alice**: Confirming clean markdown card output."));
        assert!(!fallback_on_empty_llm.contains("Summary of #"));

        // Verify summarize_thread endpoint end-to-end
        let resp = summarize_thread(State(state), Path(thread.id.clone())).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 65536).await.unwrap();
        let json_body: serde_json::Value = serde_json::from_slice(&body).unwrap();

        let summary_text = json_body["summary"].as_str().unwrap();
        assert!(summary_text.starts_with("### Highlights\n\n"));
        assert!(summary_text.contains("- **Builder**: Implemented summary sanitizer."));
        assert!(summary_text.contains("- **Alice**: Confirming clean markdown card output."));
        assert!(!summary_text.contains("Prior metadata summary"));
        assert!(!summary_text.contains("Legacy system summary"));
        assert!(!summary_text.contains("[Thinking"));
        assert!(!summary_text.contains("[Using tool"));

        assert_eq!(
            json_body["message"]["metadata"],
            json!({ "kind": "summary", "title": "Thread Summary" })
        );

        let updated_msgs = db.list_thread_messages(&thread.id).unwrap();
        let persisted = updated_msgs.last().unwrap();
        assert_eq!(persisted.sender_type, "system");
        assert_eq!(persisted.sender_name, "Summary");
        assert_eq!(persisted.content, summary_text);
        assert_eq!(
            persisted.metadata,
            Some(json!({ "kind": "summary", "title": "Thread Summary" }))
        );
    }

    #[tokio::test]
    async fn test_pr_guide_ask_validation_and_prompt() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };

        // 1. Empty question rejected with 400
        let empty_resp = ask_pr_guide_question_route(
            State(state.clone()),
            Json(PrGuideAskReq {
                scope_type: Some("global".into()),
                scope_id: None,
                root: None,
                mode: Some("auto".into()),
                path: "backend/src/routes.rs".into(),
                side: Some("new".into()),
                line: Some(12),
                code_snippet: None,
                hunk_diff: None,
                question: "   ".into(),
                history: None,
            }),
        )
        .await;
        assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);

        // 2. Traversal path rejected with 400
        let traversal_resp = ask_pr_guide_question_route(
            State(state.clone()),
            Json(PrGuideAskReq {
                scope_type: Some("global".into()),
                scope_id: None,
                root: None,
                mode: Some("auto".into()),
                path: "../etc/passwd".into(),
                side: Some("new".into()),
                line: Some(1),
                code_snippet: None,
                hunk_diff: None,
                question: "What is this?".into(),
                history: None,
            }),
        )
        .await;
        assert_eq!(traversal_resp.status(), StatusCode::BAD_REQUEST);

        // 3. Disallowed root rejected with 403
        let bad_root_resp = ask_pr_guide_question_route(
            State(state),
            Json(PrGuideAskReq {
                scope_type: Some("global".into()),
                scope_id: None,
                root: Some("/tmp".into()),
                mode: Some("auto".into()),
                path: "backend/src/routes.rs".into(),
                side: Some("new".into()),
                line: Some(10),
                code_snippet: None,
                hunk_diff: None,
                question: "Why does this exist?".into(),
                history: None,
            }),
        )
        .await;
        assert_eq!(bad_root_resp.status(), StatusCode::FORBIDDEN);

        // 4. Prompt builder includes thread goal, location, snippet, hunk, and Q&A history
        let prompt = build_pr_guide_ask_prompt(
            None,
            "backend/src/pr_guide.rs",
            "new",
            193,
            Some("let out = run_git_string(dir, &[\"rev-parse\", \"--show-toplevel\"]).ok()?;"),
            Some("@@ -0,0 +189,12 @@\n+fn git_toplevel() {}"),
            "full file diff",
            &[PrGuideQaTurn {
                question: "What does rev-parse return?".into(),
                answer: "It returns the repo root path.".into(),
            }],
            "Why canonicalize after checking?",
        );
        assert!(prompt.contains("File: backend/src/pr_guide.rs (Line 193, new side)"));
        assert!(prompt.contains("Focused Line:"));
        assert!(prompt.contains("Focused Hunk Diff:"));
        assert!(prompt.contains("Q1: What does rev-parse return?"));
        assert!(prompt.contains("Why canonicalize after checking?"));
    }

    #[tokio::test]
    async fn test_granular_refinement_resolution_promotes_and_updates_goal() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };

        let thread = db
            .create_thread(CreateThreadReq {
                title: "Focus Timer".into(),
                slug: None,
                topic: Some("Build focus timer".into()),
                participant_ids: vec!["bot-tech-lead".into()],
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

        let wf = ThreadWorkflow {
            stage: "grilling".into(),
            goal: "Build a 25:00 focus timer".into(),
            difficulty: "simple".into(),
            risk: "low".into(),
            needs_grill: true,
            goal_version: 1,
            updated_at: Utc::now().to_rfc3339(),
            ..Default::default()
        };
        db.update_thread_workflow(&thread.id, Some(&wf)).unwrap();

        let dec = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Add custom duration preset".into(),
                    summary: "Allow 25m / 50m preset toggle".into(),
                    refines_layer: Some("goal".into()),
                    refines_section: Some("Scope".into()),
                    proposed_change: Some("Include 25m and 50m presets".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(dec.category, "product");
        assert_eq!(dec.refines_layer.as_deref(), Some("goal"));
        assert_eq!(dec.refines_section.as_deref(), Some("Scope"));

        let resp = update_decision(
            State(state),
            Path(dec.id.clone()),
            Json(UpdateDecisionReq {
                status: Some("resolved".into()),
                resolution: Some("Support 25m and 50m presets".into()),
                post_to_main: Some(false),
                ..Default::default()
            }),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 65536).await.unwrap();
        let json_val: serde_json::Value = serde_json::from_slice(&body).unwrap();

        let updated_wf = &json_val["parent_thread"]["workflow"];
        assert_eq!(updated_wf["goal_version"], json!(2));
        assert_eq!(updated_wf["last_refined_section"], json!("Scope"));
        assert!(updated_wf["last_refined_at"].as_str().is_some());
        assert!(updated_wf["last_refined_note"]
            .as_str()
            .unwrap()
            .contains("Support 25m and 50m presets"));
    }

    #[tokio::test]
    async fn test_guide_review_route_validation_and_persistence() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };

        // 1. Missing both path and update_id rejected with 400
        let empty_resp = post_workspace_guide_review_route(
            State(state.clone()),
            Json(GuideReviewReq {
                scope_type: Some("global".into()),
                scope_id: None,
                repo_root: None,
                path: None,
                update_id: None,
                reviewed: true,
            }),
        )
        .await;
        assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);

        // 2. Traversal path rejected with 400
        let traversal_resp = post_workspace_guide_review_route(
            State(state.clone()),
            Json(GuideReviewReq {
                scope_type: Some("global".into()),
                scope_id: None,
                repo_root: None,
                path: Some("../etc/passwd".into()),
                update_id: None,
                reviewed: true,
            }),
        )
        .await;
        assert_eq!(traversal_resp.status(), StatusCode::BAD_REQUEST);

        // 3. Disallowed root rejected with 403
        let bad_root_resp = post_workspace_guide_review_route(
            State(state.clone()),
            Json(GuideReviewReq {
                scope_type: Some("global".into()),
                scope_id: None,
                repo_root: Some("/tmp".into()),
                path: Some("src/main.rs".into()),
                update_id: None,
                reviewed: true,
            }),
        )
        .await;
        assert_eq!(bad_root_resp.status(), StatusCode::FORBIDDEN);

        // 4. End-to-end review toggle on a temp git repo
        let tmp_repo = std::env::temp_dir().join(format!(
            "clankers-guide-review-route-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&tmp_repo).unwrap();
        let run_git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .arg("-C")
                .arg(&tmp_repo)
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {:?} failed", args);
        };
        run_git(&["init", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test User"]);
        std::fs::write(tmp_repo.join("app.rs"), "fn main() {}\n").unwrap();
        run_git(&["add", "."]);
        run_git(&["commit", "-m", "chore: init"]);
        std::fs::write(
            tmp_repo.join("app.rs"),
            "fn main() { println!(\"hello\"); }\n",
        )
        .unwrap();

        let proj = db
            .create_project(CreateProjectReq {
                name: format!("GuideReviewTest-{}", uuid::Uuid::new_v4()),
                path: Some(tmp_repo.to_string_lossy().to_string()),
                description: String::new(),
                color: String::new(),
            })
            .unwrap();

        let review_resp = post_workspace_guide_review_route(
            State(state),
            Json(GuideReviewReq {
                scope_type: Some("global".into()),
                scope_id: None,
                repo_root: Some(proj.path.clone()),
                path: None,
                update_id: Some("rev-1".into()),
                reviewed: true,
            }),
        )
        .await;
        assert_eq!(review_resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(review_resp.into_body(), 131072)
            .await
            .unwrap();
        let val: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(val["ok"], json!(true));
        assert_eq!(val["guide_doc"]["update_count"], json!(1));
        assert_eq!(val["guide_doc"]["unreviewed_update_count"], json!(0));
        assert_eq!(val["guide_doc"]["updates"][0]["reviewed"], json!(true));

        let _ = std::fs::remove_dir_all(&tmp_repo);
    }

    #[tokio::test]
    async fn test_workspace_file_and_lsp_routes_containment_and_happy_path() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            db: db.clone(),
            runs: RunManager::new(db.clone()),
        };

        let tmp_root = std::env::temp_dir().join(format!(
            "clankers-file-viewer-test-{}",
            uuid::Uuid::new_v4()
        ));
        let outside_dir = std::env::temp_dir().join(format!(
            "clankers-file-viewer-outside-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(tmp_root.join("src")).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();

        let canon_root = std::fs::canonicalize(&tmp_root).unwrap();
        let outside_file = outside_dir.join("secret.txt");
        std::fs::write(&outside_file, "top secret").unwrap();

        let sample_ts = canon_root.join("src").join("demo.ts");
        std::fs::write(
            &sample_ts,
            "export interface Config {\n  port: number;\n}\n\nexport function startServer(cfg: Config) {\n  return cfg.port;\n}\n",
        )
        .unwrap();

        let big_file = canon_root.join("large.txt");
        std::fs::write(&big_file, "a".repeat(MAX_WORKSPACE_FILE_BYTES + 128)).unwrap();

        db.create_project(CreateProjectReq {
            name: format!("FileViewerProj-{}", uuid::Uuid::new_v4()),
            path: Some(canon_root.to_string_lossy().to_string()),
            description: String::new(),
            color: String::new(),
        })
        .unwrap();

        // 1. Happy path: relative path with explicit allowed root
        let ok_rel = get_workspace_file_route(
            State(state.clone()),
            Query(WorkspaceFileQuery {
                path: "src/demo.ts".into(),
                scope_type: Some("global".into()),
                scope_id: None,
                root: Some(canon_root.to_string_lossy().to_string()),
            }),
        )
        .await;
        assert_eq!(ok_rel.status(), StatusCode::OK);
        let body = axum::body::to_bytes(ok_rel.into_body(), 131072).await.unwrap();
        let val: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(val["path"], json!(sample_ts.to_string_lossy()));
        assert_eq!(val["rel_path"], json!("src/demo.ts"));
        assert_eq!(val["name"], json!("demo.ts"));
        assert_eq!(val["root"], json!(canon_root.to_string_lossy()));
        assert_eq!(val["language"], json!("typescript"));
        assert_eq!(val["line_count"], json!(7));
        assert_eq!(val["truncated"], json!(false));

        // 2. Happy path: truncation when file > 512 KB
        let big_resp = get_workspace_file_route(
            State(state.clone()),
            Query(WorkspaceFileQuery {
                path: big_file.to_string_lossy().to_string(),
                scope_type: None,
                scope_id: None,
                root: None,
            }),
        )
        .await;
        assert_eq!(big_resp.status(), StatusCode::OK);
        let big_body = axum::body::to_bytes(big_resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let big_val: serde_json::Value = serde_json::from_slice(&big_body).unwrap();
        assert_eq!(big_val["truncated"], json!(true));
        assert_eq!(
            big_val["content"].as_str().unwrap().len(),
            MAX_WORKSPACE_FILE_BYTES
        );
        assert_eq!(big_val["language"], json!("plaintext"));

        // 3. Traversal relative path rejected with 403
        let trav_resp = get_workspace_file_route(
            State(state.clone()),
            Query(WorkspaceFileQuery {
                path: "../../etc/passwd".into(),
                scope_type: Some("global".into()),
                scope_id: None,
                root: Some(canon_root.to_string_lossy().to_string()),
            }),
        )
        .await;
        assert_eq!(trav_resp.status(), StatusCode::FORBIDDEN);

        // 4. Absolute path outside allowed roots rejected with 403
        let outside_resp = get_workspace_file_route(
            State(state.clone()),
            Query(WorkspaceFileQuery {
                path: outside_file.to_string_lossy().to_string(),
                scope_type: None,
                scope_id: None,
                root: None,
            }),
        )
        .await;
        assert_eq!(outside_resp.status(), StatusCode::FORBIDDEN);

        // 5. Missing file inside allowed root returns 404
        let missing_resp = get_workspace_file_route(
            State(state.clone()),
            Query(WorkspaceFileQuery {
                path: "src/does_not_exist.ts".into(),
                scope_type: None,
                scope_id: None,
                root: Some(canon_root.to_string_lossy().to_string()),
            }),
        )
        .await;
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);

        // 6. Disallowed explicit root returns 403
        let bad_root = get_workspace_file_route(
            State(state.clone()),
            Query(WorkspaceFileQuery {
                path: "secret.txt".into(),
                scope_type: None,
                scope_id: None,
                root: Some(outside_dir.to_string_lossy().to_string()),
            }),
        )
        .await;
        assert_eq!(bad_root.status(), StatusCode::FORBIDDEN);

        // 7. LSP routes reject paths outside allowed roots with 403
        let lsp_bad_status = get_lsp_status_route(
            State(state.clone()),
            Query(LspStatusQuery {
                path: outside_file.to_string_lossy().to_string(),
                root: None,
                scope_type: None,
                scope_id: None,
            }),
        )
        .await;
        assert_eq!(lsp_bad_status.status(), StatusCode::FORBIDDEN);

        let lsp_bad_sym = post_lsp_symbols_route(
            State(state.clone()),
            Json(LspFileReq {
                path: outside_file.to_string_lossy().to_string(),
                root: None,
                scope_type: None,
                scope_id: None,
            }),
        )
        .await;
        assert_eq!(lsp_bad_sym.status(), StatusCode::FORBIDDEN);

        // 8. LSP status + symbols work for a valid workspace file (even without TS LSP installed -> fallback)
        let status_ok = get_lsp_status_route(
            State(state.clone()),
            Query(LspStatusQuery {
                path: sample_ts.to_string_lossy().to_string(),
                root: Some(canon_root.to_string_lossy().to_string()),
                scope_type: None,
                scope_id: None,
            }),
        )
        .await;
        assert_eq!(status_ok.status(), StatusCode::OK);
        let status_body = axum::body::to_bytes(status_ok.into_body(), 65536).await.unwrap();
        let status_val: serde_json::Value = serde_json::from_slice(&status_body).unwrap();
        assert_eq!(status_val["language"], json!("typescript"));

        // Markdown file guarantees fallback symbols without spawning any external binary
        let readme = canon_root.join("README.md");
        std::fs::write(&readme, "# Demo\n\n## Usage\n\nHello.\n").unwrap();
        let sym_ok = post_lsp_symbols_route(
            State(state.clone()),
            Json(LspFileReq {
                path: readme.to_string_lossy().to_string(),
                root: Some(canon_root.to_string_lossy().to_string()),
                scope_type: None,
                scope_id: None,
            }),
        )
        .await;
        assert_eq!(sym_ok.status(), StatusCode::OK);
        let sym_body = axum::body::to_bytes(sym_ok.into_body(), 65536).await.unwrap();
        let sym_val: serde_json::Value = serde_json::from_slice(&sym_body).unwrap();
        assert_eq!(sym_val["source"], json!("fallback"));
        assert_eq!(sym_val["symbols"][0]["name"], json!("Demo"));
        assert_eq!(sym_val["symbols"][0]["children"][0]["name"], json!("Usage"));

        let _ = std::fs::remove_dir_all(&tmp_root);
        let _ = std::fs::remove_dir_all(&outside_dir);
    }

    #[tokio::test]
    async fn test_context_usage_routes_return_ok_json() {
        let bot_resp = get_bot_context_usage(Path("bot-usage-test".to_string())).await;
        assert_eq!(bot_resp.status(), StatusCode::OK);
        let bot_body = axum::body::to_bytes(bot_resp.into_body(), 4096).await.unwrap();
        let bot_json: serde_json::Value = serde_json::from_slice(&bot_body).unwrap();
        assert_eq!(bot_json["active_tokens"], json!(0));
        assert_eq!(bot_json["source"], json!("none"));
        assert_eq!(bot_json["turns"], json!(0));

        let thread_resp = get_thread_context_usage(Path("thread-usage-test".to_string())).await;
        assert_eq!(thread_resp.status(), StatusCode::OK);
        let thread_body = axum::body::to_bytes(thread_resp.into_body(), 4096).await.unwrap();
        let thread_json: serde_json::Value = serde_json::from_slice(&thread_body).unwrap();
        assert_eq!(thread_json["active_tokens"], json!(0));
        assert_eq!(thread_json["source"], json!("none"));
        assert_eq!(thread_json["turns"], json!(0));
    }

    #[tokio::test]
    async fn test_context_reset_routes_return_ok_json() {
        let bot_resp = reset_bot_context(Path("bot-reset-test".to_string())).await;
        assert_eq!(bot_resp.status(), StatusCode::OK);
        let bot_body = axum::body::to_bytes(bot_resp.into_body(), 4096).await.unwrap();
        let bot_json: serde_json::Value = serde_json::from_slice(&bot_body).unwrap();
        assert_eq!(bot_json["ok"], json!(true));
        assert!(bot_json["evicted_sessions"].is_u64());

        let thread_resp = reset_thread_context(Path("thread-reset-test".to_string())).await;
        assert_eq!(thread_resp.status(), StatusCode::OK);
        let thread_body = axum::body::to_bytes(thread_resp.into_body(), 4096).await.unwrap();
        let thread_json: serde_json::Value = serde_json::from_slice(&thread_body).unwrap();
        assert_eq!(thread_json["ok"], json!(true));
        assert!(thread_json["evicted_sessions"].is_u64());
    }

    #[tokio::test]
    async fn test_start_implementing_bypasses_spec_review_and_enforces_stage_guards() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Skip Spec Review Test".into(),
                slug: None,
                topic: None,
                participant_ids: vec!["bot-tech-lead".into()],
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

        // 1. No workflow -> 400 Bad Request
        let no_wf_err = start_implementing_stream(
            State(state.clone()),
            Path(thread.id.clone()),
            None,
        )
        .await
        .err()
        .expect("start-implementing without workflow should fail");
        assert_eq!(no_wf_err.status(), StatusCode::BAD_REQUEST);

        // 2. Grilling -> Implementing (bypasses spec_review)
        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("grilling".into()),
                goal: Some("Ship feature without formal spec".into()),
                ..Default::default()
            }),
        )
        .await;
        let dec = db
            .create_decision(
                &thread.id,
                CreateDecisionReq {
                    title: "Auth Strategy".into(),
                    summary: "Use session cookies".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let _ = db
            .update_decision(
                &dec.id,
                UpdateDecisionReq {
                    status: Some("resolved".into()),
                    resolution: Some("Use HTTP-only session cookies".into()),
                    ..Default::default()
                },
            )
            .unwrap();

        let started = start_implementing_stream(
            State(state.clone()),
            Path(thread.id.clone()),
            Some(Json(ApproveSpecReq {
                spec_markdown: None,
                apply_recommended_team: Some(false),
            })),
        )
        .await;
        assert!(started.is_ok(), "start-implementing from grilling should succeed");

        let updated = db.get_thread(&thread.id).unwrap().unwrap();
        let wf = updated.workflow.expect("workflow should exist");
        assert_eq!(wf.stage, "implementing");
        let msgs = db.list_thread_messages(&thread.id).unwrap();
        let trigger = msgs
            .iter()
            .find(|m| {
                m.metadata
                    .as_ref()
                    .and_then(|meta| meta.get("kind"))
                    .and_then(|k| k.as_str())
                    == Some("implementation_started")
            })
            .expect("implementation_started trigger message should be inserted");
        assert!(trigger.content.contains("1 settled decision"));
        assert!(trigger.content.contains("no formal spec required"));

        // 3. Already implementing -> 409 Conflict
        let already_impl_err = start_implementing_stream(
            State(state.clone()),
            Path(thread.id.clone()),
            None,
        )
        .await
        .err()
        .expect("start-implementing from implementing should fail");
        assert_eq!(already_impl_err.status(), StatusCode::CONFLICT);

        // 4. Done stage -> 409 Conflict
        let _ = update_thread_workflow(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(UpdateThreadWorkflowReq {
                stage: Some("done".into()),
                ..Default::default()
            }),
        )
        .await;
        let done_err = start_implementing_stream(
            State(state),
            Path(thread.id.clone()),
            None,
        )
        .await
        .err()
        .expect("start-implementing from done should fail");
        assert_eq!(done_err.status(), StatusCode::CONFLICT);
    }
}
