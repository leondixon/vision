use crate::artifacts;
use crate::bot_code;
use crate::computer;
use crate::db::Database;
use crate::guide_store;
use crate::integrations;
use crate::linear::{
    CreateLinearCommentReq, CreateLinearIssueReq, CreateLinearReactionReq, LinearClient,
    LinearIssue, LinearIssuesFilter, LinearWorkspaceSnapshot, UpdateLinearCommentReq,
    UpdateLinearIssueReq,
};
use crate::llm;
use crate::lsp;
use crate::macos;
use crate::models::*;
use crate::orchestrator;
use crate::pr_guide;
use crate::runs::{RunEvent, RunManager};
use crate::scheduler;
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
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
        .route("/api/bots/{id}/code", get(get_bot_code_tree))
        .route(
            "/api/bots/{id}/code/file",
            get(get_bot_code_file)
                .put(put_bot_code_file)
                .delete(delete_bot_code_file),
        )
        .route("/api/bots/{id}/code/exec", post(exec_bot_code_route))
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
        .route("/api/bots/{id}/triggers", get(list_bot_triggers).post(create_bot_trigger))
        .route("/api/triggers/{id}", patch(update_bot_trigger).delete(delete_bot_trigger))
        .route("/api/triggers/{id}/run", post(run_bot_trigger_now))
        .route("/api/bots/{id}/job-runs", get(list_bot_job_runs))
        .route("/api/webhooks/bot/{trigger_id}", post(bot_trigger_webhook))
        .route("/api/skills", get(list_all_skills))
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
        .route("/api/linear/status", get(linear_status))
        .route("/api/linear/connect", post(connect_linear).delete(disconnect_linear))
        .route("/api/linear/workspace", get(linear_workspace))
        .route("/api/linear/issues", get(list_linear_issues).post(create_linear_issue))
        .route(
            "/api/linear/issues/{issue_id}",
            get(get_linear_issue)
                .patch(update_linear_issue)
                .delete(archive_linear_issue),
        )
        .route("/api/linear/issues/{issue_id}/comments", post(create_linear_comment))
        .route("/api/linear/issues/{issue_id}/ask", post(ask_linear_team))
        .route("/api/linear/awaiting", get(list_linear_awaiting))
        .route("/api/linear/awaiting/{id}/check", post(check_linear_awaiting))
        .route("/api/linear/awaiting/{id}", delete(cancel_linear_awaiting))
        .route(
            "/api/linear/webhook-config",
            get(get_linear_webhook_config).patch(update_linear_webhook_config),
        )
        .route("/api/webhooks/linear", post(linear_webhook))
        .route(
            "/api/linear/comments/{comment_id}",
            patch(update_linear_comment).delete(delete_linear_comment),
        )
        .route("/api/linear/reactions", post(create_linear_reaction))
        .route("/api/linear/reactions/{reaction_id}", delete(delete_linear_reaction))
        .route("/api/linear/notifications", get(list_linear_notifications))
        .route(
            "/api/linear/notifications/{id}/read",
            post(mark_linear_notification_read),
        )
        .route("/api/linear/issues/{issue_id}/start-work", post(start_linear_issue_work))
        .route(
            "/api/linear/issues/{issue_id}/sync-solution",
            post(sync_linear_issue_solution),
        )
        .route("/api/linear/mappings", get(list_linear_mappings).put(upsert_linear_mapping))
        .route(
            "/api/linear/mappings/{scope_type}/{scope_id}",
            delete(delete_linear_mapping),
        )
        .route("/api/threads", get(list_threads).post(create_thread))
        .route("/api/threads/{id}", get(get_thread).patch(update_thread).delete(delete_thread))
        .route("/api/threads/{id}/workflow", patch(update_thread_workflow))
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
            "/api/threads/{id}/workflow/swarm-decision",
            post(decide_thread_swarm),
        )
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
        .route("/api/mentions/search", get(search_mentions))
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
    let _bot = state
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

    let (run_rx, initial_events) = state
        .runs
        .start_bot_run(&id, user_msg, req.model_override, req.skill_ids)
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

async fn get_bot_context_usage(Path(id): Path<String>) -> Response {
    Json(integrations::get_scope_context_usage(&format!("dm:{id}")).await).into_response()
}

async fn get_thread_context_usage(Path(id): Path<String>) -> Response {
    Json(integrations::get_scope_context_usage(&format!("thread:{id}:")).await).into_response()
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
            code_dir: None,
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

async fn process_thread_context_refs(
    db: &Database,
    thread_id: &str,
    initial_thread: &Thread,
    raw_refs: &[ContextRef],
) -> (Vec<ContextRef>, Option<String>) {
    let mut cleaned_refs: Vec<ContextRef> = Vec::new();
    let mut seen: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    for r in raw_refs {
        let kind = r.kind.trim().to_ascii_lowercase();
        let id = r.id.trim().to_string();
        let label = r.label.trim().to_string();
        if kind.is_empty() || id.is_empty() || label.is_empty() {
            continue;
        }
        if seen.insert((kind.clone(), id.clone())) {
            cleaned_refs.push(ContextRef {
                kind,
                id,
                label,
                subtitle: r
                    .subtitle
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                url: r
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            });
        }
    }

    if cleaned_refs.is_empty() {
        return (Vec::new(), None);
    }

    let mut current_thread = initial_thread.clone();
    let mut attached_project = false;
    let mut context_blocks: Vec<String> = Vec::new();
    let linear_token = db
        .get_connector_token("conn-linear")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());

    for cref in &mut cleaned_refs {
        match cref.kind.as_str() {
            "project" => {
                if let Ok(Some(project)) = db.get_project(&cref.id) {
                    if cref.subtitle.is_none() && !project.path.trim().is_empty() {
                        cref.subtitle = Some(project.path.clone());
                    }
                    if !current_thread.projects.iter().any(|p| p.id == project.id) {
                        if let Ok(Some((_, updated))) = db.add_thread_project(thread_id, &project.id)
                        {
                            current_thread = updated;
                            attached_project = true;
                        }
                    } else {
                        attached_project = true;
                    }
                }
            }
            "ticket" => {
                if let Some(ref token) = linear_token {
                    let client = LinearClient::new();
                    if let Ok(detail) = client.fetch_issue_detail(token, &cref.id).await {
                        let issue = &detail.issue;
                        if cref.url.is_none() && !issue.url.trim().is_empty() {
                            cref.url = Some(issue.url.clone());
                        }
                        if cref.subtitle.is_none() && !issue.title.trim().is_empty() {
                            cref.subtitle = Some(issue.title.clone());
                        }
                        if !issue.identifier.trim().is_empty() {
                            cref.label = issue.identifier.clone();
                        }
                        context_blocks.push(orchestrator::format_referenced_ticket_context(&detail));

                        if current_thread.linear_issue_id.is_none() {
                            if let Ok(Some(linked)) = db.set_thread_linear_link(
                                thread_id,
                                &issue.id,
                                &issue.identifier,
                                Some(&issue.url),
                                Some(&issue.team_id),
                                issue.project_id.as_deref(),
                            ) {
                                current_thread = linked;
                            }
                        }

                        if let Ok(Some(mapping)) = db.resolve_linear_repo_mapping(
                            issue.project_id.as_deref(),
                            Some(&issue.team_id),
                        ) {
                            let mapped_project_id = mapping.project_id.clone().or_else(|| {
                                if !mapping.repo_path.trim().is_empty() {
                                    ensure_project_for_repo_path(db, &mapping.repo_path).ok()
                                } else {
                                    None
                                }
                            });
                            if let Some(pid) = mapped_project_id {
                                if !current_thread.projects.iter().any(|p| p.id == pid) {
                                    if let Ok(Some((_, updated))) =
                                        db.add_thread_project(thread_id, &pid)
                                    {
                                        current_thread = updated;
                                        attached_project = true;
                                    }
                                } else {
                                    attached_project = true;
                                }
                            }
                        }
                    }
                }
            }
            "chat" => {
                if cref.id != thread_id {
                    if let Ok(Some(ref_thread)) = db.get_thread(&cref.id) {
                        if cref.subtitle.is_none() && !ref_thread.title.trim().is_empty() {
                            cref.subtitle = Some(ref_thread.title.clone());
                        }
                        let decisions = db
                            .list_thread_decisions(&ref_thread.id, None)
                            .unwrap_or_default();
                        let messages = db.list_thread_messages(&ref_thread.id).unwrap_or_default();
                        context_blocks.push(orchestrator::format_referenced_chat_context(
                            &ref_thread,
                            &decisions,
                            &messages,
                        ));
                    }
                }
            }
            "person" => {
                context_blocks.push(orchestrator::format_referenced_person_context(cref));
            }
            _ => {}
        }
    }

    if attached_project {
        if let Ok(Some(latest)) = db.get_thread(thread_id) {
            let _ = crate::worktrees::ensure_thread_worktree(db, &latest);
        }
    }

    let resolved = if context_blocks.is_empty() {
        None
    } else {
        Some(context_blocks.join("\n\n"))
    };
    (cleaned_refs, resolved)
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

    let settings = state
        .db
        .get_settings()
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (context_refs, mut resolved_context) =
        process_thread_context_refs(&state.db, &id, &initial_thread, &req.context_refs).await;

    let active_skills = if !req.skill_ids.is_empty() {
        state
            .db
            .get_skills_by_ids(&req.skill_ids)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    if !active_skills.is_empty() {
        let mut skill_block = String::from("### Active Slash Skills\n");
        for sk in &active_skills {
            skill_block.push_str(&format!("- **/{}**: {}\n", sk.name, sk.instructions.trim()));
        }
        let skill_block = skill_block.trim_end().to_string();
        resolved_context = Some(match resolved_context {
            Some(existing) if !existing.trim().is_empty() => format!("{existing}\n\n{skill_block}"),
            _ => skill_block,
        });
    }

    let model_override = req
        .model_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let msg_metadata = if !context_refs.is_empty()
        || resolved_context.is_some()
        || !active_skills.is_empty()
        || model_override.is_some()
    {
        let mut meta = serde_json::Map::new();
        if !context_refs.is_empty() {
            meta.insert("context_refs".into(), json!(context_refs));
        }
        if !active_skills.is_empty() {
            let skill_chips: Vec<serde_json::Value> = active_skills
                .iter()
                .map(|s| json!({ "id": s.id, "name": s.name }))
                .collect();
            meta.insert("skills".into(), json!(skill_chips));
        }
        if let Some(ref ov) = model_override {
            meta.insert("model_override".into(), json!(ov));
        }
        if let Some(ref resolved) = resolved_context {
            meta.insert("resolved_context".into(), json!(resolved));
        }
        Some(serde_json::Value::Object(meta))
    } else {
        None
    };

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
            vec![],
            req.attachments.clone(),
            msg_metadata,
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, user_msg, vec![], false, vec![])
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    if !context_refs.is_empty() {
        if let Ok(Some(updated_thread)) = state.db.get_thread(&id) {
            initial_events.push(ThreadStreamEvent::WorkflowUpdated {
                thread: updated_thread,
            });
        }
    }

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);

    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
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

    let mut workflow_tasks_changed = false;
    if let Some(mut wf) = thread.workflow.clone() {
        if !wf.tasks.is_empty() {
            let harness_bot = llm::default_chat_harness_bot();
            let prev_tasks = wf.tasks.clone();
            orchestrator::advance_workflow_tasks_for_turn(
                &mut wf.tasks,
                &harness_bot,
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

    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, trigger_msg, vec![], false, vec![])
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
        let harness_bot = llm::default_chat_harness_bot();
        orchestrator::advance_workflow_tasks_for_turn(
            &mut wf.tasks,
            &harness_bot,
            "implementing",
            "start",
        );
    }
    wf.updated_at = now;

    let updated_thread = state
        .db
        .update_thread_workflow(&id, Some(&wf))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .unwrap_or(thread);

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
            "Spec approved — proceed with direct implementation and report blockers as Action Cards if needed.",
            wf.spec_message_id.clone(),
            vec![],
            vec![],
            Some(json!({
                "kind": "spec_approved",
                "goal": wf.goal,
                "spec_message_id": wf.spec_message_id,
            })),
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, approved_msg, vec![], false, vec![])
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let latest_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(updated_thread);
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
    _body: Option<Json<ApproveSpecReq>>,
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
        let harness_bot = llm::default_chat_harness_bot();
        orchestrator::advance_workflow_tasks_for_turn(
            &mut wf.tasks,
            &harness_bot,
            "implementing",
            "start",
        );
    }
    wf.updated_at = now;

    let updated_thread = state
        .db
        .update_thread_workflow(&id, Some(&wf))
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?
        .unwrap_or(thread);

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
            "Start implementing directly using the {settled_decisions_count} settled {noun} (no formal spec required) — proceed with direct implementation and report blockers as Action Cards if needed."
        )
    } else {
        "Start implementing directly (no formal spec required) — proceed with direct implementation and report blockers as Action Cards if needed.".to_string()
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
            })),
            false,
        )
        .map_err(|e| err_resp(StatusCode::INTERNAL_SERVER_ERROR, e))?;

    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, trigger_msg, vec![], false, vec![])
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let latest_thread = state.db.get_thread(&id).ok().flatten().unwrap_or(updated_thread);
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

    let (run_rx, mut initial_events) = state
        .runs
        .start_thread_run(&id, user_msg, vec![], false, vec![])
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

    let (run_rx, initial_events) = state
        .runs
        .start_thread_run(&id, resume_msg, vec![], false, vec![])
        .await
        .map_err(|(status, msg)| err_resp(status, msg))?;

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(128);
    forward_thread_events_to_sse(tx, initial_events, run_rx);
    Ok(Sse::new(ReceiverStream::new(rx)).keep_alive(KeepAlive::default()))
}

#[derive(Deserialize)]
struct SwarmDecisionReq {
    action: String, // "accept" | "dismiss"
}

async fn decide_thread_swarm(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SwarmDecisionReq>,
) -> Response {
    let action = req.action.trim().to_ascii_lowercase();
    if action != "accept" && action != "dismiss" {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Invalid action: expected 'accept' or 'dismiss'.".into(),
        );
    }

    let thread = match state.db.get_thread(&id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some(mut wf) = thread.workflow.clone() else {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Thread does not have an active workflow.".into(),
        );
    };

    let Some(mut suggestion) = wf.swarm_suggestion.clone() else {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Thread does not have a swarm suggestion to decide on.".into(),
        );
    };

    let now = Utc::now().to_rfc3339();
    if action == "dismiss" {
        suggestion.dismissed = true;
        suggestion.accepted = false;
        wf.swarm_suggestion = Some(suggestion);
        wf.updated_at = now;
        let updated = match state.db.update_thread_workflow(&id, Some(&wf)) {
            Ok(Some(t)) => t,
            Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        return Json(json!({
            "ok": true,
            "thread": updated,
            "started": false
        }))
        .into_response();
    }

    // action == "accept"
    if suggestion.tracks.len() < 2 {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Swarm suggestion requires at least 2 parallel tracks.".into(),
        );
    }

    suggestion.accepted = true;
    suggestion.dismissed = false;
    let tracks_snapshot = suggestion.tracks.clone();
    wf.swarm_suggestion = Some(suggestion);
    wf.stage = "implementing".to_string();

    if wf.tasks.is_empty() || orchestrator::can_expand_coarse_tasks_from_plan(&wf.tasks) {
        wf.tasks = tracks_snapshot
            .iter()
            .enumerate()
            .map(|(idx, tr)| WorkflowTask {
                id: format!("task-{}", idx + 1),
                title: match tr.scope.as_deref() {
                    Some(sc) if !sc.trim().is_empty() => format!("{} ({})", tr.title, sc.trim()),
                    _ => tr.title.clone(),
                },
                status: if idx == 0 {
                    "in_progress".to_string()
                } else {
                    "pending".to_string()
                },
                owner_bot_id: None,
                owner_bot_name: None,
            })
            .collect();
    }
    wf.updated_at = now;

    let updated_thread = match state.db.update_thread_workflow(&id, Some(&wf)) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let track_lines: Vec<String> = tracks_snapshot
        .iter()
        .enumerate()
        .map(|(i, tr)| {
            let scope_suffix = tr
                .scope
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!(" — `{s}`"))
                .unwrap_or_default();
            let tier_suffix = tr
                .model_tier
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| format!(" [{s}]"))
                .unwrap_or_default();
            format!("{}. **{}**{}{}", i + 1, tr.title, scope_suffix, tier_suffix)
        })
        .collect();

    let kickoff_content = format!(
        "Swarm accepted — execute these {} parallel tracks using subagents/parallel tool calls, update `WorkflowTask` statuses as each track progresses, commit each verified unit atomically, and conclude with a concise Proposed Solution:\n{}",
        tracks_snapshot.len(),
        track_lines.join("\n")
    );

    let settings = state.db.get_settings().unwrap_or_default();
    let kickoff_msg = match state.db.insert_thread_message(
        &id,
        "user",
        None,
        &settings.user_name,
        None,
        None,
        None,
        &kickoff_content,
        None,
        vec![],
        vec![],
        Some(json!({
            "kind": "swarm_accepted",
            "tracks": tracks_snapshot,
        })),
        false,
    ) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let started = state
        .runs
        .start_thread_run(&id, kickoff_msg, vec![], false, vec![])
        .await
        .is_ok();

    let latest_thread = state
        .db
        .get_thread(&id)
        .ok()
        .flatten()
        .unwrap_or(updated_thread);

    Json(json!({
        "ok": true,
        "thread": latest_thread,
        "started": started
    }))
    .into_response()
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
    let responder = match target_msg.sender_bot_id.as_deref() {
        Some(bid) => state
            .db
            .get_bot(bid)
            .ok()
            .flatten()
            .unwrap_or_else(llm::default_chat_harness_bot),
        None => llm::default_chat_harness_bot(),
    };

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
            None,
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
    if !llm::is_chat_harness_bot(bot) {
        if let Some(ws) = build_bot_workspace_context(db, bot) {
            if !ws.trim().is_empty() {
                parts.push(ws);
            }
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
    let mut parts: Vec<String> = Vec::new();

    if thread.parent_thread_id.is_none() && thread.decision_id.is_none() {
        let decisions = db.list_thread_decisions(&thread.id, None).unwrap_or_default();
        let wf_ctx = orchestrator::build_workflow_prompt_context(thread, &[], &[], &decisions);
        if !wf_ctx.trim().is_empty() {
            parts.push(wf_ctx);
        }
    }

    // Inject resolved @context_refs from the most recent user message(s) in this thread
    if let Ok(messages) = db.list_thread_messages(&thread.id) {
        if let Some(resolved) = messages
            .iter()
            .rev()
            .filter(|m| m.sender_type == "user")
            .take(2)
            .find_map(|m| {
                m.metadata
                    .as_ref()
                    .and_then(|meta| meta.get("resolved_context"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
        {
            parts.push(format!("REFERENCED CONTEXT (@mentions):\n{resolved}"));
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

    let workspace_ctx = build_bot_workspace_context(&state.db, &bot);

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);
    let db = state.db.clone();
    let _ = origin_msg_id;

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
            workspace_ctx,
            Vec::new(),
            Some(db.clone()),
            Some(art_hook.clone()),
            None,
        );
        let mut full_text = String::new();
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
                            let visible = art_filter.push(&delta);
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
        let tail = art_filter.finish();
        if !tail.is_empty() {
            let _ = tx.send(send_ev(StreamEvent::Delta { text: tail })).await;
        }

        let (raw_final_content, thread_ref) = if full_text.trim().is_empty() {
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
        code_dir: None,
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

// ============================================================================
// Linear Source-of-Truth & Ticket-to-Swarm Routes
// ============================================================================

#[derive(Deserialize)]
struct ConnectLinearReq {
    api_key: String,
}

#[derive(Deserialize, Default)]
struct StartLinearWorkReq {
    #[serde(default)]
    mode: String, // "swarm" | "grill"
    #[serde(default)]
    model_tier: Option<String>, // "neon" | "hydrogen"
    #[serde(default)]
    repo_path: Option<String>,
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    #[allow(dead_code)]
    clankers_team_id: Option<String>,
    #[serde(default)]
    extra_instructions: Option<String>,
}

#[derive(Deserialize, Default)]
struct SyncLinearSolutionReq {
    thread_id: String,
    #[serde(default)]
    comment_body: Option<String>,
    #[serde(default)]
    target_state: Option<String>, // "review" | "completed"
    #[serde(default)]
    merge_worktree: bool,
}

fn require_linear_token(db: &Database) -> Result<String, Response> {
    match db.get_connector_token("conn-linear") {
        Ok(Some(tok)) if !tok.trim().is_empty() => Ok(tok),
        Ok(_) => Err(err_resp(
            StatusCode::PRECONDITION_REQUIRED,
            "Linear API key is not configured. Connect Linear with a personal API key first."
                .to_string(),
        )),
        Err(e) => Err(err_resp(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

async fn hydrate_linear_issues_with_threads(state: &AppState, issues: &mut [LinearIssue]) {
    let linked_threads = state
        .db
        .list_threads_with_linear_issues()
        .unwrap_or_default();
    let active_runs = state.runs.list_active_summaries().await;
    let active_thread_ids: std::collections::HashSet<String> = active_runs
        .into_iter()
        .filter(|r| r.scope_type == "thread")
        .map(|r| r.scope_id)
        .collect();

    let mut by_issue: std::collections::HashMap<String, Thread> = std::collections::HashMap::new();
    for t in linked_threads {
        if let Some(ref lid) = t.linear_issue_id {
            by_issue.entry(lid.clone()).or_insert(t);
        }
    }

    for issue in issues.iter_mut() {
        if let Some(thr) = by_issue.get(&issue.id) {
            issue.linked_thread_id = Some(thr.id.clone());
            issue.linked_thread_stage = thr.workflow.as_ref().map(|w| w.stage.clone());
            issue.linked_thread_working = active_thread_ids.contains(&thr.id);
            issue.linked_worktree_branch = thr.worktree_branch.clone();
        }
    }
}

async fn linear_status(State(state): State<AppState>) -> Response {
    let token = state
        .db
        .get_connector_token("conn-linear")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());
    let has_token = token.is_some();
    Json(json!({
        "connected": has_token,
        "has_token": has_token
    }))
    .into_response()
}

async fn connect_linear(
    State(state): State<AppState>,
    Json(req): Json<ConnectLinearReq>,
) -> Response {
    let api_key = req.api_key.trim().to_string();
    if api_key.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Linear API key cannot be empty".into());
    }
    let client = LinearClient::new();
    let viewer = match client.fetch_viewer(&api_key).await {
        Ok(v) => v,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, e),
    };
    if let Err(e) = state
        .db
        .update_connector_credentials("conn-linear", Some(api_key.clone()), None)
    {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    crate::linear::invalidate_linear_cache().await;
    let mappings = state.db.list_linear_repo_mappings().unwrap_or_default();
    let workspace = client.fetch_workspace(&api_key, mappings).await.ok();
    Json(json!({
        "ok": true,
        "viewer": viewer,
        "workspace": workspace
    }))
    .into_response()
}

async fn disconnect_linear(State(state): State<AppState>) -> Response {
    match state
        .db
        .update_connector_credentials("conn-linear", None, None)
    {
        Ok(_) => {
            crate::linear::invalidate_linear_cache().await;
            Json(json!({ "ok": true, "connected": false })).into_response()
        }
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn linear_workspace(State(state): State<AppState>) -> Response {
    let mappings = state.db.list_linear_repo_mappings().unwrap_or_default();
    let token = match state.db.get_connector_token("conn-linear") {
        Ok(Some(t)) if !t.trim().is_empty() => t,
        Ok(_) => {
            return Json(LinearWorkspaceSnapshot {
                connected: false,
                organization: None,
                viewer: None,
                teams: vec![],
                projects: vec![],
                cycles: vec![],
                users: vec![],
                mappings,
                error: None,
            })
            .into_response();
        }
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let client = LinearClient::new();
    match client.fetch_workspace(&token, mappings.clone()).await {
        Ok(snap) => Json(snap).into_response(),
        Err(e) => Json(LinearWorkspaceSnapshot {
            connected: false,
            organization: None,
            viewer: None,
            teams: vec![],
            projects: vec![],
            cycles: vec![],
            users: vec![],
            mappings,
            error: Some(e),
        })
        .into_response(),
    }
}

async fn list_linear_issues(
    State(state): State<AppState>,
    Query(filter): Query<LinearIssuesFilter>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.fetch_issues(&token, &filter).await {
        Ok(mut issues) => {
            hydrate_linear_issues_with_threads(&state, &mut issues).await;
            Json(issues).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn create_linear_issue(
    State(state): State<AppState>,
    Json(req): Json<CreateLinearIssueReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.create_issue(&token, &req).await {
        Ok(issue) => {
            crate::linear::invalidate_linear_cache().await;
            (StatusCode::CREATED, Json(issue)).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_linear_issue(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.fetch_issue_detail(&token, &issue_id).await {
        Ok(mut detail) => {
            hydrate_linear_issues_with_threads(&state, std::slice::from_mut(&mut detail.issue))
                .await;
            Json(detail).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn update_linear_issue(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
    Json(req): Json<UpdateLinearIssueReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.update_issue(&token, &issue_id, &req).await {
        Ok(mut issue) => {
            crate::linear::invalidate_linear_cache().await;
            hydrate_linear_issues_with_threads(&state, std::slice::from_mut(&mut issue)).await;
            Json(issue).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize, Default)]
struct MentionSearchQuery {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

fn trim_mention_description(raw: &str, max_chars: usize) -> String {
    let normalized = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.chars().count() <= max_chars {
        return normalized;
    }
    let mut out: String = normalized
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect();
    out.push('…');
    out
}

async fn search_mentions(
    State(state): State<AppState>,
    Query(query): Query<MentionSearchQuery>,
) -> Response {
    let raw_q = query.q.unwrap_or_default();
    let trimmed_q = raw_q.trim().trim_start_matches('@');
    let q_lower = trimmed_q.to_ascii_lowercase();
    let limit = query.limit.unwrap_or(8).clamp(1, 20);

    // 1. Local Clankers Projects
    let mut projects_out: Vec<serde_json::Value> = Vec::new();
    if let Ok(local_projects) = state.db.list_projects() {
        for p in local_projects {
            if !q_lower.is_empty()
                && !p.name.to_ascii_lowercase().contains(&q_lower)
                && !p.path.to_ascii_lowercase().contains(&q_lower)
                && !p.description.to_ascii_lowercase().contains(&q_lower)
            {
                continue;
            }
            projects_out.push(json!({
                "id": p.id,
                "name": p.name,
                "description": trim_mention_description(&p.description, 280),
                "path": p.path,
                "color": p.color,
                "source": "local",
                "url": serde_json::Value::Null,
                "lead_name": serde_json::Value::Null,
                "state": serde_json::Value::Null,
                "progress": serde_json::Value::Null
            }));
            if projects_out.len() >= limit {
                break;
            }
        }
    }

    // 2. Non-archived top-level Clankers Chats (Threads)
    let mut chats_out: Vec<serde_json::Value> = Vec::new();
    if let Ok(threads) = state.db.list_threads() {
        for t in threads {
            if t.status.eq_ignore_ascii_case("archived")
                || t.parent_thread_id.is_some()
                || t.decision_id.is_some()
            {
                continue;
            }
            let matches_q = q_lower.is_empty()
                || t.title.to_ascii_lowercase().contains(&q_lower)
                || t.slug.to_ascii_lowercase().contains(&q_lower)
                || t.topic.to_ascii_lowercase().contains(&q_lower)
                || t.linear_issue_identifier
                    .as_deref()
                    .is_some_and(|id| id.to_ascii_lowercase().contains(&q_lower));
            if !matches_q {
                continue;
            }
            chats_out.push(json!({
                "id": t.id,
                "slug": t.slug,
                "title": t.title,
                "topic": t.topic,
                "status": t.status,
                "linear_issue_identifier": t.linear_issue_identifier,
                "updated_at": t.updated_at
            }));
            if chats_out.len() >= limit {
                break;
            }
        }
    }

    // 3. Cached Linear Projects, Tickets, and People (when connected)
    let token = state
        .db
        .get_connector_token("conn-linear")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty());
    let linear_connected = token.is_some();
    let mut tickets_out: Vec<serde_json::Value> = Vec::new();
    let mut people_out: Vec<serde_json::Value> = Vec::new();

    if let Some(ref api_key) = token {
        let (ws_res, issues_res) = tokio::join!(
            crate::linear::get_cached_workspace(api_key, vec![]),
            crate::linear::get_cached_recent_issues(api_key)
        );

        if let Ok(ws) = ws_res {
            for lp in ws.projects {
                if !q_lower.is_empty()
                    && !lp.name.to_ascii_lowercase().contains(&q_lower)
                    && !lp.description.to_ascii_lowercase().contains(&q_lower)
                {
                    continue;
                }
                projects_out.push(json!({
                    "id": lp.id,
                    "name": lp.name,
                    "description": trim_mention_description(&lp.description, 280),
                    "path": serde_json::Value::Null,
                    "color": lp.color.unwrap_or_else(|| "#5e6ad2".to_string()),
                    "source": "linear",
                    "url": if lp.url.trim().is_empty() { serde_json::Value::Null } else { json!(lp.url) },
                    "lead_name": lp.lead_name,
                    "state": if lp.state.trim().is_empty() { serde_json::Value::Null } else { json!(lp.state) },
                    "progress": lp.progress
                }));
                if projects_out.len() >= limit * 2 {
                    break;
                }
            }

            for u in ws.users {
                let matches_u = q_lower.is_empty()
                    || u.display_name.to_ascii_lowercase().contains(&q_lower)
                    || u.name.to_ascii_lowercase().contains(&q_lower)
                    || u.email.to_ascii_lowercase().contains(&q_lower);
                if !matches_u {
                    continue;
                }
                people_out.push(json!({
                    "id": u.id,
                    "name": u.name,
                    "display_name": u.display_name,
                    "email": u.email,
                    "url": u.url,
                    "avatar_url": u.avatar_url
                }));
                if people_out.len() >= limit {
                    break;
                }
            }
        }

        let mut matched_issues: Vec<LinearIssue> = Vec::new();
        if let Ok(issues) = issues_res {
            for iss in issues {
                let matches_i = q_lower.is_empty()
                    || iss.identifier.to_ascii_lowercase().contains(&q_lower)
                    || iss.title.to_ascii_lowercase().contains(&q_lower)
                    || iss
                        .project_name
                        .as_deref()
                        .is_some_and(|p| p.to_ascii_lowercase().contains(&q_lower));
                if matches_i {
                    matched_issues.push(iss);
                }
            }
        }

        // Direct identifier lookup when query looks like ENG-123 and isn't already in cached results
        if crate::linear::looks_like_linear_identifier(trimmed_q) {
            let has_exact = matched_issues
                .iter()
                .any(|i| i.identifier.eq_ignore_ascii_case(trimmed_q));
            if !has_exact {
                if let Ok(Some(exact)) =
                    crate::linear::lookup_issue_by_identifier(api_key, trimmed_q).await
                {
                    matched_issues.insert(0, exact);
                }
            }
        }

        for iss in matched_issues.into_iter().take(limit) {
            tickets_out.push(json!({
                "id": iss.id,
                "identifier": iss.identifier,
                "title": iss.title,
                "description": trim_mention_description(&iss.description, 280),
                "state": iss.state,
                "priority": iss.priority,
                "priority_label": iss.priority_label,
                "project_name": iss.project_name,
                "url": iss.url
            }));
        }
    }

    Json(json!({
        "projects": projects_out,
        "chats": chats_out,
        "tickets": tickets_out,
        "people": people_out,
        "linear_connected": linear_connected
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct ArchiveLinearIssueQuery {
    #[serde(default)]
    trash: bool,
}

#[derive(Deserialize, Default)]
struct ListLinearNotificationsQuery {
    limit: Option<usize>,
    #[serde(default)]
    include_archived: bool,
}

async fn archive_linear_issue(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
    Query(q): Query<ArchiveLinearIssueQuery>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.archive_issue(&token, &issue_id, q.trash).await {
        Ok(archived) => {
            crate::linear::invalidate_linear_cache().await;
            Json(json!({
                "ok": true,
                "archived": archived,
                "issue_id": issue_id
            }))
            .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn create_linear_comment(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
    Json(req): Json<CreateLinearCommentReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client
        .create_comment(&token, &issue_id, &req.body, req.parent_id.as_deref())
        .await
    {
        Ok(comment) => (StatusCode::CREATED, Json(comment)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_linear_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
    Json(req): Json<UpdateLinearCommentReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.update_comment(&token, &comment_id, &req.body).await {
        Ok(comment) => Json(comment).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_linear_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.delete_comment(&token, &comment_id).await {
        Ok(deleted) => Json(json!({
            "ok": true,
            "deleted": deleted,
            "comment_id": comment_id
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn create_linear_reaction(
    State(state): State<AppState>,
    Json(req): Json<CreateLinearReactionReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.add_reaction(&token, &req).await {
        Ok(reaction) => (StatusCode::CREATED, Json(reaction)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_linear_reaction(
    State(state): State<AppState>,
    Path(reaction_id): Path<String>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.remove_reaction(&token, &reaction_id).await {
        Ok(deleted) => Json(json!({
            "ok": true,
            "deleted": deleted,
            "reaction_id": reaction_id
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn list_linear_notifications(
    State(state): State<AppState>,
    Query(q): Query<ListLinearNotificationsQuery>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client
        .fetch_notifications(&token, q.limit, q.include_archived)
        .await
    {
        Ok(notifications) => Json(notifications).into_response(),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn mark_linear_notification_read(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    match client.mark_notification_read(&token, &id).await {
        Ok(read_at) => Json(json!({
            "ok": true,
            "id": id,
            "read_at": read_at
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn list_linear_mappings(State(state): State<AppState>) -> Response {
    match state.db.list_linear_repo_mappings() {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn upsert_linear_mapping(
    State(state): State<AppState>,
    Json(req): Json<UpsertLinearRepoMappingReq>,
) -> Response {
    match state.db.upsert_linear_repo_mapping(req) {
        Ok(m) => Json(m).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_linear_mapping(
    State(state): State<AppState>,
    Path((scope_type, scope_id)): Path<(String, String)>,
) -> Response {
    match state.db.delete_linear_repo_mapping(&scope_type, &scope_id) {
        Ok(deleted) => Json(json!({ "deleted": deleted })).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn ensure_project_for_repo_path(db: &Database, repo_path: &str) -> Result<String, String> {
    let trimmed = repo_path.trim();
    if trimmed.is_empty() {
        return Err("repo_path is empty".to_string());
    }
    let norm = trimmed.trim_end_matches('/');
    if let Ok(projects) = db.list_projects() {
        if let Some(existing) = projects
            .iter()
            .find(|p| p.path.trim().trim_end_matches('/') == norm)
        {
            return Ok(existing.id.clone());
        }
    }
    let name = std::path::Path::new(norm)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Repository")
        .to_string();
    let created = db.create_project(CreateProjectReq {
        name,
        description: "Linked from Linear workspace".to_string(),
        path: Some(norm.to_string()),
        color: "#5e6ad2".to_string(),
    })?;
    Ok(created.id)
}

async fn start_linear_issue_work(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
    Json(req): Json<StartLinearWorkReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let client = LinearClient::new();
    let detail = match client.fetch_issue_detail(&token, &issue_id).await {
        Ok(d) => d,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e),
    };
    let issue = &detail.issue;
    let mode = if req.mode.trim().eq_ignore_ascii_case("grill") {
        "grill"
    } else {
        "swarm"
    };

    let mapping = state
        .db
        .resolve_linear_repo_mapping(issue.project_id.as_deref(), Some(&issue.team_id))
        .ok()
        .flatten();

    let model_tier = req
        .model_tier
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| mapping.as_ref().map(|m| m.default_model.clone()))
        .unwrap_or_else(|| "neon".to_string());

    // Resolve local project_id / repo_path
    let mut project_ids: Vec<String> = Vec::new();
    let mut resolved_repo_path: Option<String> = None;

    if let Some(pid) = req
        .project_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        project_ids.push(pid.to_string());
        if let Ok(Some(proj)) = state.db.get_project(pid) {
            resolved_repo_path = Some(proj.path);
        }
    } else if let Some(rpath) = req
        .repo_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Ok(pid) = ensure_project_for_repo_path(&state.db, rpath) {
            project_ids.push(pid);
        }
        resolved_repo_path = Some(rpath.to_string());
    } else if let Some(ref m) = mapping {
        if let Some(ref pid) = m.project_id {
            project_ids.push(pid.clone());
            if let Ok(Some(proj)) = state.db.get_project(pid) {
                resolved_repo_path = Some(proj.path);
            }
        } else if !m.repo_path.trim().is_empty() {
            if let Ok(pid) = ensure_project_for_repo_path(&state.db, &m.repo_path) {
                project_ids.push(pid);
            }
            resolved_repo_path = Some(m.repo_path.clone());
        }
    }

    // Chats are decoupled from job-runner bots and run directly via the neutral plain-LLM harness.
    let participant_ids: Vec<String> = Vec::new();
    let team_ids: Vec<String> = Vec::new();

    let mut thread = match state.db.find_thread_by_linear_issue(&issue.id) {
        Ok(Some(existing)) => {
            for pid in &project_ids {
                if !existing.projects.iter().any(|p| &p.id == pid) {
                    let _ = state.db.add_thread_project(&existing.id, pid);
                }
            }
            state
                .db
                .get_thread(&existing.id)
                .ok()
                .flatten()
                .unwrap_or(existing)
        }
        Ok(None) => {
            let slug = orchestrator::derive_thread_slug(&format!(
                "{}-{}",
                issue.identifier, issue.title
            ));
            let created = match state.db.create_thread(CreateThreadReq {
                title: format!("{}: {}", issue.identifier, issue.title),
                slug: Some(slug),
                topic: Some(format!("Linear {} — {}", issue.identifier, issue.title)),
                participant_ids,
                team_ids,
                project_ids,
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: Some("orchestrated".to_string()),
                acp_working_dir: resolved_repo_path.clone(),
            }) {
                Ok(t) => t,
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            };
            state
                .db
                .set_thread_linear_link(
                    &created.id,
                    &issue.id,
                    &issue.identifier,
                    Some(&issue.url),
                    Some(&issue.team_id),
                    issue.project_id.as_deref(),
                )
                .ok()
                .flatten()
                .unwrap_or(created)
        }
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if !thread.projects.is_empty() || thread.acp_working_dir.is_some() {
        if crate::worktrees::ensure_thread_worktree(&state.db, &thread).is_ok() {
            if let Ok(Some(refreshed)) = state.db.get_thread(&thread.id) {
                thread = refreshed;
            }
        }
    }

    let now = Utc::now().to_rfc3339();
    let is_easy = model_tier.eq_ignore_ascii_case("hydrogen");
    let wf = if mode == "grill" {
        ThreadWorkflow {
            stage: "intake".to_string(),
            goal: format!("{}: {}", issue.identifier, issue.title),
            context_summary: issue.description.clone(),
            difficulty: if is_easy { "simple" } else { "moderate" }.to_string(),
            risk: if is_easy { "low" } else { "medium" }.to_string(),
            needs_grill: true,
            rationale: format!("Started from Linear ticket {}", issue.identifier),
            updated_at: now.clone(),
            ..Default::default()
        }
    } else {
        ThreadWorkflow {
            stage: "implementing".to_string(),
            goal: format!("{}: {}", issue.identifier, issue.title),
            context_summary: issue.description.clone(),
            difficulty: if is_easy { "simple" } else { "moderate" }.to_string(),
            risk: if is_easy { "low" } else { "medium" }.to_string(),
            needs_grill: false,
            rationale: format!(
                "Autonomous swarm started from Linear {} ({})",
                issue.identifier, model_tier
            ),
            spec_markdown: if issue.description.trim().is_empty() {
                format!("# {} — {}", issue.identifier, issue.title)
            } else {
                format!(
                    "# {} — {}\n\n{}",
                    issue.identifier,
                    issue.title,
                    issue.description.trim()
                )
            },
            spec_approved_at: Some(now.clone()),
            updated_at: now.clone(),
            ..Default::default()
        }
    };

    if let Ok(Some(updated)) = state.db.update_thread_workflow(&thread.id, Some(&wf)) {
        thread = updated;
    }

    let settings = state.db.get_settings().unwrap_or_default();
    let kickoff = orchestrator::build_linear_ticket_kickoff_prompt(
        &detail,
        mode,
        &model_tier,
        req.extra_instructions.as_deref(),
    );

    let trigger_msg = match state.db.insert_thread_message(
        &thread.id,
        "user",
        None,
        &settings.user_name,
        None,
        None,
        None,
        &kickoff,
        None,
        vec![],
        vec![],
        Some(json!({
            "kind": "linear_ticket_kickoff",
            "linear_issue_id": issue.id,
            "linear_issue_identifier": issue.identifier,
            "mode": mode,
            "model_tier": model_tier,
        })),
        false,
    ) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let _ = state
        .runs
        .start_thread_run(&thread.id, trigger_msg, vec![], false, vec![])
        .await;

    // Best-effort two-way Linear status sync -> In Progress ("started")
    let auto_sync = mapping.as_ref().map(|m| m.auto_sync_status).unwrap_or(true);
    let mut linear_state_updated = false;
    if auto_sync && !issue.team_id.is_empty() {
        if let Ok(states) = client.fetch_team_states(&token, &issue.team_id).await {
            if let Some(started_id) = crate::linear::pick_workflow_state_id(&states, "started") {
                let already_started = issue
                    .state
                    .as_ref()
                    .map(|s| s.id == started_id || s.state_type.eq_ignore_ascii_case("started"))
                    .unwrap_or(false);
                if !already_started {
                    let patch = UpdateLinearIssueReq {
                        state_id: Some(started_id),
                        ..Default::default()
                    };
                    if client.update_issue(&token, &issue.id, &patch).await.is_ok() {
                        linear_state_updated = true;
                    }
                }
            }
        }
    }

    let refreshed_thread = state
        .db
        .get_thread(&thread.id)
        .ok()
        .flatten()
        .unwrap_or(thread);

    Json(json!({
        "thread": refreshed_thread,
        "issue_identifier": issue.identifier,
        "linear_state_updated": linear_state_updated,
        "repo_path": resolved_repo_path,
        "model_tier": model_tier,
        "mode": mode
    }))
    .into_response()
}

async fn sync_linear_issue_solution(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
    Json(req): Json<SyncLinearSolutionReq>,
) -> Response {
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let thread = match state.db.get_thread(&req.thread_id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Linked thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let mut merged = false;
    if req.merge_worktree {
        match crate::worktrees::merge_thread_worktree(&state.db, &thread) {
            Ok(_) => merged = true,
            Err((status, msg)) => return err_resp(status, msg),
        }
    }

    let client = LinearClient::new();
    let detail = match client.fetch_issue_detail(&token, &issue_id).await {
        Ok(d) => d,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e),
    };

    let comment_text = req
        .comment_body
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let msgs = state.db.list_thread_messages(&thread.id).unwrap_or_default();
            let last_bot_summary = msgs
                .iter()
                .rev()
                .find(|m| m.sender_type == "bot" && !m.content.trim().is_empty())
                .map(|m| orchestrator::strip_workflow_blocks(&m.content))
                .unwrap_or_else(|| "Work completed in Clankers.".to_string());
            let branch_note = thread
                .worktree_branch
                .as_deref()
                .map(|b| format!("\n\n**Branch:** `{b}`{}", if merged { " (merged)" } else { "" }))
                .unwrap_or_default();
            format!(
                "### Proposed Solution (Clankers)\n\n{}{}",
                last_bot_summary.trim(),
                branch_note
            )
        });

    let posted_comment = match client
        .create_comment(&token, &issue_id, &comment_text, None)
        .await
    {
        Ok(c) => c,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e),
    };

    let mut state_updated = false;
    if let Some(target) = req.target_state.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !detail.issue.team_id.is_empty() {
            if let Ok(states) = client.fetch_team_states(&token, &detail.issue.team_id).await {
                if let Some(next_state_id) = crate::linear::pick_workflow_state_id(&states, target) {
                    let patch = UpdateLinearIssueReq {
                        state_id: Some(next_state_id),
                        ..Default::default()
                    };
                    if client.update_issue(&token, &issue_id, &patch).await.is_ok() {
                        state_updated = true;
                    }
                }
            }
        }
    }

    Json(json!({
        "ok": true,
        "comment": posted_comment,
        "state_updated": state_updated,
        "merged": merged
    }))
    .into_response()
}

// ============================================================================
// Ask Team via Linear + Inbuilt Linear Webhooks & Auto-Resume Flow
// ============================================================================

#[derive(Deserialize)]
struct AskLinearTeamReq {
    thread_id: String,
    question: String,
    #[serde(default)]
    mention_user_ids: Vec<String>,
}

#[derive(Deserialize, Default)]
struct ListLinearAwaitingQuery {
    #[serde(default)]
    thread_id: Option<String>,
    #[serde(default)]
    status: Option<String>,
}

#[derive(Deserialize)]
struct UpdateLinearWebhookConfigReq {
    #[serde(default)]
    secret: Option<String>,
}

fn decode_hex_bytes(hex_str: &str) -> Option<Vec<u8>> {
    let s = hex_str.trim();
    if s.is_empty() || s.len() % 2 != 0 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let hi = (chunk[0] as char).to_digit(16)?;
        let lo = (chunk[1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

pub(crate) fn verify_linear_webhook_signature(
    secret: &str,
    raw_body: &[u8],
    signature_header: Option<&str>,
) -> bool {
    let trimmed_secret = secret.trim();
    if trimmed_secret.is_empty() {
        return true;
    }
    let Some(sig_hex) = signature_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some(sig_bytes) = decode_hex_bytes(sig_hex) else {
        return false;
    };
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, trimmed_secret.as_bytes());
    ring::hmac::verify(&key, raw_body, &sig_bytes).is_ok()
}

pub(crate) fn find_reply_comment_for_awaiting<'a>(
    awaiting: &LinearAwaitingInput,
    comments: &'a [crate::linear::LinearComment],
) -> Option<&'a crate::linear::LinearComment> {
    if let Some(ref q_cid) = awaiting.question_comment_id {
        if let Some(pos) = comments.iter().position(|c| &c.id == q_cid) {
            return comments
                .iter()
                .skip(pos + 1)
                .find(|c| &c.id != q_cid && !c.body.trim().is_empty());
        }
    }
    let awaiting_ts = chrono::DateTime::parse_from_rfc3339(&awaiting.created_at).ok();
    comments.iter().find(|c| {
        if awaiting.question_comment_id.as_deref() == Some(c.id.as_str()) {
            return false;
        }
        if c.body.trim().is_empty() {
            return false;
        }
        match (
            awaiting_ts,
            chrono::DateTime::parse_from_rfc3339(&c.created_at).ok(),
        ) {
            (Some(at), Some(ct)) => ct > at,
            _ => c.created_at.as_str() > awaiting.created_at.as_str(),
        }
    })
}

pub(crate) async fn ingest_linear_reply_and_resume(
    db: &Database,
    runs: &RunManager,
    awaiting: &LinearAwaitingInput,
    comment_id: Option<&str>,
    author: Option<&str>,
    body: &str,
) -> Result<Option<LinearAwaitingInput>, String> {
    let reply_body = body.trim();
    if reply_body.is_empty() {
        return Ok(None);
    }
    let author_name = author
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Linear Teammate");

    // Atomic transition waiting -> answered prevents double-triggering between webhook & poller.
    let Some(answered) =
        db.mark_linear_awaiting_answered(&awaiting.id, comment_id, Some(author_name), reply_body)?
    else {
        return Ok(None);
    };

    let issue_label = if !answered.linear_issue_identifier.trim().is_empty() {
        answered.linear_issue_identifier.as_str()
    } else {
        answered.linear_issue_id.as_str()
    };

    let formatted_content = format!(
        "**Linear reply from {} on {}**\n> Question: {}\n\n{}\n\nPlease incorporate this answer from the team and continue.",
        author_name,
        issue_label,
        answered.question_body.trim(),
        reply_body
    );

    let reply_msg = db.insert_thread_message(
        &answered.thread_id,
        "user",
        None,
        author_name,
        None,
        None,
        None,
        &formatted_content,
        None,
        vec![],
        vec![],
        Some(json!({
            "kind": "linear_team_reply",
            "awaiting_id": answered.id,
            "linear_issue_id": answered.linear_issue_id,
            "linear_issue_identifier": answered.linear_issue_identifier,
            "author": author_name,
            "comment_id": comment_id,
            "question": answered.question_body,
            "reply_body": reply_body
        })),
        false,
    )?;

    if db.get_thread(&answered.thread_id).ok().flatten().is_some() {
        let _ = runs
            .start_thread_run(&answered.thread_id, reply_msg, vec![], false, vec![])
            .await;
    }

    Ok(Some(answered))
}

async fn check_waiting_entries_via_api(
    db: &Database,
    runs: &RunManager,
    token: &str,
    entries: &[LinearAwaitingInput],
) -> Result<Vec<LinearAwaitingInput>, String> {
    let mut by_issue: std::collections::HashMap<String, Vec<LinearAwaitingInput>> =
        std::collections::HashMap::new();
    for entry in entries {
        if entry.status == "waiting" {
            by_issue
                .entry(entry.linear_issue_id.clone())
                .or_default()
                .push(entry.clone());
        }
    }
    if by_issue.is_empty() {
        return Ok(Vec::new());
    }

    let client = LinearClient::new();
    let mut answered_list = Vec::new();
    for (issue_id, waiting_items) in by_issue {
        let Ok(detail) = client.fetch_issue_detail(token, &issue_id).await else {
            continue;
        };
        for item in waiting_items {
            if let Some(reply) = find_reply_comment_for_awaiting(&item, &detail.comments) {
                if let Ok(Some(done)) = ingest_linear_reply_and_resume(
                    db,
                    runs,
                    &item,
                    Some(&reply.id),
                    Some(&reply.user_name),
                    &reply.body,
                )
                .await
                {
                    answered_list.push(done);
                }
            }
        }
    }
    Ok(answered_list)
}

pub fn spawn_linear_awaiting_poller(db: Database, runs: RunManager) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(25));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        // Skip immediate tick at startup so boot stays instant
        interval.tick().await;
        loop {
            interval.tick().await;
            let waiting = match db.list_linear_awaiting_inputs(None, Some("waiting")) {
                Ok(list) if !list.is_empty() => list,
                _ => continue,
            };
            let token = match db.get_connector_token("conn-linear") {
                Ok(Some(t)) if !t.trim().is_empty() => t,
                _ => continue,
            };
            let _ = check_waiting_entries_via_api(&db, &runs, &token, &waiting).await;
        }
    });
}

async fn ask_linear_team(
    State(state): State<AppState>,
    Path(issue_id): Path<String>,
    Json(req): Json<AskLinearTeamReq>,
) -> Response {
    let question = req.question.trim();
    if question.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Question cannot be empty".into());
    }
    let thread = match state.db.get_thread(req.thread_id.trim()) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Thread not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };

    let client = LinearClient::new();
    let raw_target = issue_id.trim();
    let (resolved_uuid, display_identifier) = if crate::linear::looks_like_linear_identifier(raw_target)
    {
        if thread
            .linear_issue_identifier
            .as_deref()
            .is_some_and(|i| i.eq_ignore_ascii_case(raw_target))
        {
            if let Some(ref uuid) = thread.linear_issue_id {
                (
                    uuid.clone(),
                    thread
                        .linear_issue_identifier
                        .clone()
                        .unwrap_or_else(|| raw_target.to_ascii_uppercase()),
                )
            } else {
                match client.fetch_issue_summary_by_id(&token, raw_target).await {
                    Ok(Some(iss)) => (iss.id, iss.identifier),
                    Ok(None) => {
                        return err_resp(
                            StatusCode::NOT_FOUND,
                            format!("Linear issue '{raw_target}' not found"),
                        )
                    }
                    Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e),
                }
            }
        } else {
            match client.fetch_issue_summary_by_id(&token, raw_target).await {
                Ok(Some(iss)) => (iss.id, iss.identifier),
                Ok(None) => {
                    return err_resp(
                        StatusCode::NOT_FOUND,
                        format!("Linear issue '{raw_target}' not found"),
                    )
                }
                Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e),
            }
        }
    } else {
        let ident = if thread.linear_issue_id.as_deref() == Some(raw_target) {
            thread.linear_issue_identifier.clone().unwrap_or_default()
        } else {
            client
                .fetch_issue_summary_by_id(&token, raw_target)
                .await
                .ok()
                .flatten()
                .map(|i| i.identifier)
                .unwrap_or_default()
        };
        (raw_target.to_string(), ident)
    };

    let workspace = crate::linear::get_cached_workspace(&token, vec![])
        .await
        .ok();
    let mut mention_urls: Vec<String> = Vec::new();
    let mut mentioned_names: Vec<String> = Vec::new();
    if let Some(ref ws) = workspace {
        for uid in &req.mention_user_ids {
            let trimmed = uid.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(u) = ws.users.iter().find(|u| {
                u.id == trimmed
                    || u.display_name.eq_ignore_ascii_case(trimmed)
                    || u.name.eq_ignore_ascii_case(trimmed)
            }) {
                if !mentioned_names.contains(&u.display_name) {
                    mentioned_names.push(u.display_name.clone());
                }
                if let Some(ref url) = u.url {
                    if !url.trim().is_empty() {
                        mention_urls.push(url.trim().to_string());
                    }
                } else {
                    mention_urls.push(format!("@{}", u.display_name));
                }
            }
        }
    }

    let comment_body = if mention_urls.is_empty() {
        question.to_string()
    } else {
        format!("{} {}", mention_urls.join(" "), question)
    };

    let comment = match client
        .create_comment(&token, &resolved_uuid, &comment_body, None)
        .await
    {
        Ok(c) => c,
        Err(e) => return err_resp(StatusCode::BAD_GATEWAY, e),
    };

    let awaiting = match state.db.create_linear_awaiting_input(
        &thread.id,
        &resolved_uuid,
        &display_identifier,
        Some(&comment.id),
        question,
        mentioned_names.clone(),
    ) {
        Ok(a) => a,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let label = if !display_identifier.is_empty() {
        display_identifier.as_str()
    } else {
        resolved_uuid.as_str()
    };
    let mention_suffix = if mentioned_names.is_empty() {
        String::new()
    } else {
        format!(" (cc: {})", mentioned_names.join(", "))
    };
    let sys_body = format!("Asked team on Linear **{}**{}: {}", label, mention_suffix, question);
    let _ = state.db.insert_thread_message(
        &thread.id,
        "system",
        None,
        "Linear",
        None,
        None,
        None,
        &sys_body,
        None,
        vec![],
        vec![],
        Some(json!({
            "kind": "linear_team_question",
            "awaiting_id": awaiting.id,
            "linear_issue_id": resolved_uuid,
            "linear_issue_identifier": display_identifier,
            "comment_id": comment.id,
            "question": question,
            "mentioned_users": mentioned_names
        })),
        false,
    );

    (
        StatusCode::CREATED,
        Json(json!({
            "awaiting": awaiting,
            "comment": comment
        })),
    )
        .into_response()
}

async fn list_linear_awaiting(
    State(state): State<AppState>,
    Query(q): Query<ListLinearAwaitingQuery>,
) -> Response {
    match state
        .db
        .list_linear_awaiting_inputs(q.thread_id.as_deref(), q.status.as_deref())
    {
        Ok(list) => Json(list).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn check_linear_awaiting(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let awaiting = match state.db.get_linear_awaiting_input(&id) {
        Ok(Some(a)) => a,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Awaiting input not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if awaiting.status != "waiting" {
        return Json(json!({
            "answered": awaiting.status == "answered",
            "awaiting": awaiting
        }))
        .into_response();
    }
    let token = match require_linear_token(&state.db) {
        Ok(t) => t,
        Err(resp) => return resp,
    };

    match check_waiting_entries_via_api(&state.db, &state.runs, &token, &[awaiting.clone()]).await {
        Ok(answered_list) => {
            if let Some(updated) = answered_list.into_iter().next() {
                Json(json!({
                    "answered": true,
                    "awaiting": updated
                }))
                .into_response()
            } else {
                let latest = state
                    .db
                    .get_linear_awaiting_input(&id)
                    .ok()
                    .flatten()
                    .unwrap_or(awaiting);
                Json(json!({
                    "answered": latest.status == "answered",
                    "awaiting": latest
                }))
                .into_response()
            }
        }
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn cancel_linear_awaiting(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.cancel_linear_awaiting_input(&id) {
        Ok(Some(updated)) => Json(json!({
            "ok": true,
            "awaiting": updated
        }))
        .into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Awaiting input not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn build_linear_webhook_config(db: &Database) -> Result<LinearWebhookConfig, String> {
    let port: u16 = std::env::var("CLANKERS_PORT")
        .or_else(|_| std::env::var("PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(47821);
    let has_secret = db.get_linear_webhook_secret()?.is_some();
    let active_waiting_count = db
        .list_linear_awaiting_inputs(None, Some("waiting"))?
        .len();
    Ok(LinearWebhookConfig {
        endpoint_path: "/api/webhooks/linear".to_string(),
        local_url: format!("http://127.0.0.1:{port}/api/webhooks/linear"),
        has_secret,
        active_waiting_count,
    })
}

async fn get_linear_webhook_config(State(state): State<AppState>) -> Response {
    match build_linear_webhook_config(&state.db) {
        Ok(cfg) => Json(cfg).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_linear_webhook_config(
    State(state): State<AppState>,
    Json(req): Json<UpdateLinearWebhookConfigReq>,
) -> Response {
    if let Err(e) = state
        .db
        .set_linear_webhook_secret(req.secret.as_deref())
    {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    match build_linear_webhook_config(&state.db) {
        Ok(cfg) => Json(cfg).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn linear_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Response {
    let sig_header = headers
        .get("Linear-Signature")
        .and_then(|v| v.to_str().ok());

    if let Ok(Some(secret)) = state.db.get_linear_webhook_secret() {
        if !verify_linear_webhook_signature(&secret, &raw_body, sig_header) {
            return err_resp(
                StatusCode::UNAUTHORIZED,
                "Invalid Linear-Signature".to_string(),
            );
        }
    }

    let payload: serde_json::Value = match serde_json::from_slice(&raw_body) {
        Ok(v) => v,
        Err(e) => {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!("Invalid webhook JSON payload: {e}"),
            )
        }
    };

    let event_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let action = payload.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let mut processed = 0usize;

    if event_type == "Comment" && action == "create" {
        crate::linear::invalidate_linear_cache().await;
        if let Some(data) = payload.get("data") {
            let comment_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let issue_id = data.get("issueId").and_then(|v| v.as_str()).unwrap_or("");
            let body = data.get("body").and_then(|v| v.as_str()).unwrap_or("");
            let author = data
                .pointer("/user/displayName")
                .or_else(|| data.pointer("/user/name"))
                .or_else(|| data.get("userId"))
                .and_then(|v| v.as_str());

            if !issue_id.trim().is_empty() && !body.trim().is_empty() {
                if let Ok(waiting_list) = state.db.find_waiting_inputs_for_issue(issue_id) {
                    for waiting in waiting_list {
                        // Ignore self-echo of our own question comment
                        if !comment_id.is_empty()
                            && waiting.question_comment_id.as_deref() == Some(comment_id)
                        {
                            continue;
                        }
                        if let Ok(Some(_)) = ingest_linear_reply_and_resume(
                            &state.db,
                            &state.runs,
                            &waiting,
                            (!comment_id.is_empty()).then_some(comment_id),
                            author,
                            body,
                        )
                        .await
                        {
                            processed += 1;
                        }
                    }
                }
            }
        }
    } else if event_type == "Issue" {
        crate::linear::invalidate_linear_cache().await;
    }

    Json(json!({
        "ok": true,
        "processed": processed
    }))
    .into_response()
}

// ============================================================================
// Workspace Slash Skills & Autonomous Bot Triggers (Loops, Webhooks, Queries)
// ============================================================================

async fn list_all_skills(State(state): State<AppState>) -> Response {
    match state.db.list_all_skills() {
        Ok(skills) => Json(skills).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn list_bot_triggers(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_bot_triggers(&id) {
        Ok(triggers) => Json(triggers).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn create_bot_trigger(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateBotTriggerReq>,
) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.create_bot_trigger(&id, req) {
        Ok(trigger) => (StatusCode::CREATED, Json(trigger)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_bot_trigger(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBotTriggerReq>,
) -> Response {
    match state.db.update_bot_trigger(&id, req) {
        Ok(Some(trigger)) => Json(trigger).into_response(),
        Ok(None) => err_resp(StatusCode::NOT_FOUND, "Trigger not found".into()),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_bot_trigger(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.delete_bot_trigger(&id) {
        Ok(true) => Json(json!({ "ok": true, "deleted": true })).into_response(),
        Ok(false) => err_resp(StatusCode::NOT_FOUND, "Trigger not found".into()),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize, Default)]
struct RunBotTriggerReq {
    #[serde(default)]
    payload: Option<serde_json::Value>,
}

async fn run_bot_trigger_now(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<RunBotTriggerReq>>,
) -> Response {
    let payload = body.and_then(|Json(r)| r.payload);
    match scheduler::execute_bot_trigger_with_run_id(&state.db, &id, payload, Some("manual"), None, false).await {
        Ok(run) => Json(json!({
            "ok": true,
            "run": run
        }))
        .into_response(),
        Err(e) if e.contains("not found") => err_resp(StatusCode::NOT_FOUND, e),
        Err(e) => err_resp(StatusCode::BAD_GATEWAY, e),
    }
}

async fn list_bot_job_runs(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    match state.db.get_bot(&id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    match state.db.list_bot_job_runs(&id, 40) {
        Ok(runs) => Json(runs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn constant_time_secret_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) fn verify_bot_webhook_auth(
    secret: &str,
    raw_body: &[u8],
    headers: &HeaderMap,
) -> bool {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return true;
    }
    if let Some(hdr) = headers
        .get("X-Webhook-Secret")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
    {
        if constant_time_secret_eq(hdr.as_bytes(), trimmed.as_bytes()) {
            return true;
        }
    }
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(tok) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .map(str::trim)
        {
            if constant_time_secret_eq(tok.as_bytes(), trimmed.as_bytes()) {
                return true;
            }
        }
    }
    for sig_hdr_name in ["X-Hub-Signature-256", "Linear-Signature"] {
        if let Some(sig_raw) = headers.get(sig_hdr_name).and_then(|v| v.to_str().ok()) {
            let sig_hex = sig_raw
                .trim()
                .strip_prefix("sha256=")
                .unwrap_or(sig_raw.trim());
            if verify_linear_webhook_signature(trimmed, raw_body, Some(sig_hex)) {
                return true;
            }
        }
    }
    false
}

async fn bot_trigger_webhook(
    State(state): State<AppState>,
    Path(trigger_id): Path<String>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Response {
    let trigger = match state.db.get_bot_trigger(&trigger_id) {
        Ok(Some(t)) => t,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Trigger not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if !trigger.enabled {
        return err_resp(
            StatusCode::CONFLICT,
            "Bot trigger is currently disabled".to_string(),
        );
    }
    if let Ok(Some(secret)) = state.db.get_bot_trigger_secret(&trigger.id) {
        if !verify_bot_webhook_auth(&secret, &raw_body, &headers) {
            return err_resp(
                StatusCode::UNAUTHORIZED,
                "Invalid webhook secret or signature".to_string(),
            );
        }
    }

    let payload_val: Option<serde_json::Value> = if raw_body.is_empty() {
        None
    } else {
        match serde_json::from_slice::<serde_json::Value>(&raw_body) {
            Ok(v) => Some(v),
            Err(_) => Some(serde_json::Value::String(
                String::from_utf8_lossy(&raw_body).to_string(),
            )),
        }
    };

    let preview = payload_val
        .as_ref()
        .map(|v| {
            if let Some(s) = v.as_str() {
                s.to_string()
            } else {
                v.to_string()
            }
        })
        .unwrap_or_else(|| trigger.prompt_template.clone());

    let job_run = match state.db.create_bot_job_run(
        &trigger.bot_id,
        Some(&trigger.id),
        &trigger.name,
        "webhook",
        &preview,
    ) {
        Ok(r) => r,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let db_clone = state.db.clone();
    let tid = trigger.id.clone();
    let run_id = job_run.id.clone();
    tokio::spawn(async move {
        let _ = scheduler::execute_bot_trigger_with_run_id(
            &db_clone,
            &tid,
            payload_val,
            Some("webhook"),
            Some(&run_id),
            false,
        )
        .await;
    });

    (
        StatusCode::ACCEPTED,
        Json(json!({
            "ok": true,
            "run_id": job_run.id,
            "trigger_id": trigger.id
        })),
    )
        .into_response()
}

// ── Per-Bot Code Workspace Routes ───────────────────────────────────────────

#[derive(Deserialize)]
struct BotCodePathQuery {
    path: String,
}

#[derive(Deserialize)]
struct WriteBotCodeFileReq {
    path: String,
    content: String,
}

#[derive(Deserialize)]
struct ExecBotCodeReq {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    command: Option<String>,
}

fn map_bot_code_error(e: String) -> Response {
    let lower = e.to_ascii_lowercase();
    let status = if lower.contains("access denied") || lower.contains("escapes") {
        StatusCode::FORBIDDEN
    } else if lower.contains("not found") {
        StatusCode::NOT_FOUND
    } else if lower.contains("traversal")
        || lower.contains("absolute paths")
        || lower.contains("must be relative")
        || lower.contains("cannot be empty")
        || lower.contains("invalid path")
        || lower.contains("relative '.'")
        || lower.contains("directory")
        || lower.contains("either 'path' or 'command'")
    {
        StatusCode::BAD_REQUEST
    } else if lower.contains("timed out") {
        StatusCode::GATEWAY_TIMEOUT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    err_resp(status, e)
}

async fn get_bot_code_tree(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let db = state.db.clone();
    match tokio::task::spawn_blocking(move || bot_code::list_bot_code_tree(&db, &bot)).await {
        Ok(Ok(tree)) => Json(tree).into_response(),
        Ok(Err(e)) => map_bot_code_error(e),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn get_bot_code_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotCodePathQuery>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let db = state.db.clone();
    let rel_path = q.path;
    match tokio::task::spawn_blocking(move || {
        let code_dir = bot_code::ensure_bot_code_dir(&db, &bot)?;
        bot_code::read_bot_code_file(&code_dir, &rel_path)
    })
    .await
    {
        Ok(Ok(file)) => Json(file).into_response(),
        Ok(Err(e)) => map_bot_code_error(e),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn put_bot_code_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<WriteBotCodeFileReq>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let db = state.db.clone();
    match tokio::task::spawn_blocking(move || {
        let code_dir = bot_code::ensure_bot_code_dir(&db, &bot)?;
        bot_code::write_bot_code_file(&code_dir, &req.path, &req.content)
    })
    .await
    {
        Ok(Ok((rel_path, size))) => Json(json!({
            "ok": true,
            "rel_path": rel_path,
            "size": size
        }))
        .into_response(),
        Ok(Err(e)) => map_bot_code_error(e),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn delete_bot_code_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotCodePathQuery>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let db = state.db.clone();
    let rel_path = q.path;
    match tokio::task::spawn_blocking(move || {
        let code_dir = bot_code::ensure_bot_code_dir(&db, &bot)?;
        bot_code::delete_bot_code_file(&code_dir, &rel_path)
    })
    .await
    {
        Ok(Ok(deleted)) => Json(json!({
            "ok": true,
            "deleted": deleted
        }))
        .into_response(),
        Ok(Err(e)) => map_bot_code_error(e),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn exec_bot_code_route(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ExecBotCodeReq>,
) -> Response {
    let bot = match state.db.get_bot(&id) {
        Ok(Some(b)) => b,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, "Bot not found".into()),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let code_dir = match bot_code::ensure_bot_code_dir(&state.db, &bot) {
        Ok(dir) => dir,
        Err(e) => return map_bot_code_error(e),
    };
    match bot_code::exec_bot_code(&code_dir, req.path.as_deref(), req.command.as_deref()).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => map_bot_code_error(e),
    }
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

        let wf_resp = update_thread_workflow(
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
        assert_eq!(wf_resp.status(), StatusCode::OK);
        let wf_bytes = axum::body::to_bytes(wf_resp.into_body(), 65536).await.unwrap();
        let wf_json: serde_json::Value = serde_json::from_slice(&wf_bytes).unwrap();
        assert_eq!(wf_json["thread"]["workflow"]["stage"], json!("grilling"));
        // Team recommendation fields are ignored in plain-LLM mode
        assert_eq!(wf_json["thread"]["workflow"]["recommended_bot_ids"], json!([]));
        assert_eq!(wf_json["thread"]["participants"].as_array().unwrap().len(), 1);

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

        // 4. approve-spec in spec_review with empty spec_markdown -> 400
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

    #[tokio::test]
    async fn test_mentions_search_and_context_refs_processing() {
        let db = Database::open_in_memory().unwrap();
        let runs = RunManager::new(db.clone());
        let state = AppState {
            db: db.clone(),
            runs,
        };

        let tmp_repo = std::env::temp_dir().join(format!("clankers-mention-repo-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp_repo).unwrap();
        let proj = db
            .create_project(CreateProjectReq {
                name: "clankers-core".into(),
                description: "Core workspace".into(),
                path: Some(tmp_repo.to_string_lossy().to_string()),
                color: "#5e6ad2".into(),
            })
            .unwrap();

        let ref_chat = db
            .create_thread(CreateThreadReq {
                title: "Auth Refactor".into(),
                slug: Some("auth-refactor".into()),
                topic: Some("PKCE login migration".into()),
                participant_ids: vec![],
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
        let _ = db.insert_thread_message(
            &ref_chat.id,
            "user",
            None,
            "Leon",
            None,
            None,
            None,
            "Decided to use PKCE with HttpOnly session cookies.",
            None,
            vec![],
            vec![],
            None,
            false,
        );

        let target_chat = db
            .create_thread(CreateThreadReq {
                title: "New Task".into(),
                slug: Some("new-task".into()),
                topic: None,
                participant_ids: vec![],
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

        // 1. /api/mentions/search returns matching local projects & chats even when Linear is disconnected
        let resp = search_mentions(
            State(state.clone()),
            Query(MentionSearchQuery {
                q: Some("auth".into()),
                limit: Some(10),
            }),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["linear_connected"].as_bool(), Some(false));
        let chats = body["chats"].as_array().unwrap();
        assert!(chats.iter().any(|c| c["id"].as_str() == Some(&ref_chat.id)));

        let proj_resp = search_mentions(
            State(state),
            Query(MentionSearchQuery {
                q: Some("@clankers".into()),
                limit: Some(10),
            }),
        )
        .await;
        let proj_bytes = axum::body::to_bytes(proj_resp.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let proj_body: serde_json::Value = serde_json::from_slice(&proj_bytes).unwrap();
        let projects = proj_body["projects"].as_array().unwrap();
        assert!(projects.iter().any(|p| {
            p["id"].as_str() == Some(&proj.id)
                && p["source"].as_str() == Some("local")
                && p["description"].as_str() == Some("Core workspace")
        }));
        let long_desc = "word ".repeat(100);
        let trimmed_desc = trim_mention_description(&long_desc, 280);
        assert_eq!(trimmed_desc.chars().count(), 280);
        assert!(trimmed_desc.ends_with('…'));

        // 2. process_thread_context_refs auto-attaches local project and formats chat + person context
        let (refs, resolved) = process_thread_context_refs(
            &db,
            &target_chat.id,
            &target_chat,
            &[
                ContextRef {
                    kind: "project".into(),
                    id: proj.id.clone(),
                    label: "clankers-core".into(),
                    subtitle: None,
                    url: None,
                },
                ContextRef {
                    kind: "chat".into(),
                    id: ref_chat.id.clone(),
                    label: "auth-refactor".into(),
                    subtitle: None,
                    url: None,
                },
                ContextRef {
                    kind: "person".into(),
                    id: "u2".into(),
                    label: "Maya".into(),
                    subtitle: Some("maya@acme.dev".into()),
                    url: Some("https://linear.app/acme/profiles/maya".into()),
                },
            ],
        )
        .await;

        assert_eq!(refs.len(), 3);
        let updated_target = db.get_thread(&target_chat.id).unwrap().unwrap();
        assert!(updated_target.projects.iter().any(|p| p.id == proj.id));

        let resolved_str = resolved.expect("resolved context produced");
        assert!(resolved_str.contains("### Referenced Chat (#auth-refactor — Auth Refactor)"));
        assert!(resolved_str.contains("PKCE with HttpOnly session cookies"));
        assert!(resolved_str.contains("https://linear.app/acme/profiles/maya"));

        // 3. Storing resolved_context on user message feeds build_thread_volatile_context
        let _ = db.insert_thread_message(
            &target_chat.id,
            "user",
            None,
            "Leon",
            None,
            None,
            None,
            "Build this using @auth-refactor",
            None,
            vec![],
            vec![],
            Some(json!({
                "context_refs": refs,
                "resolved_context": resolved_str
            })),
            false,
        );
        let volatile = build_thread_volatile_context(&db, &updated_target).unwrap();
        assert!(volatile.contains("REFERENCED CONTEXT (@mentions):"));
        assert!(volatile.contains("PKCE with HttpOnly session cookies"));

        let _ = fs::remove_dir_all(&tmp_repo);
    }

    #[tokio::test]
    async fn test_linear_webhook_hmac_verification_and_comment_ingestion() {
        let db = Database::open_in_memory().unwrap();
        let runs = RunManager::new(db.clone());
        let state = AppState {
            db: db.clone(),
            runs,
        };

        let secret = "lin_wh_test_secret_42";
        db.set_linear_webhook_secret(Some(secret)).unwrap();

        let thread = db
            .create_thread(CreateThreadReq {
                title: "ENG-77: Webhook flow".into(),
                slug: Some("eng-77-webhook".into()),
                topic: None,
                participant_ids: vec![],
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

        let awaiting = db
            .create_linear_awaiting_input(
                &thread.id,
                "iss-uuid-77",
                "ENG-77",
                Some("cm-question-1"),
                "Should we enable SSO by default?",
                vec!["maya".into()],
            )
            .unwrap();

        let sign_payload = |body: &[u8]| -> String {
            let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
            let tag = ring::hmac::sign(&key, body);
            tag.as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };

        // 1. Unit-check HMAC helper directly (valid vs invalid vs missing)
        let sample_bytes = br#"{"type":"Issue","action":"update"}"#;
        let valid_sig = sign_payload(sample_bytes);
        assert!(verify_linear_webhook_signature(secret, sample_bytes, Some(&valid_sig)));
        assert!(!verify_linear_webhook_signature(secret, sample_bytes, Some("deadbeef")));
        assert!(!verify_linear_webhook_signature(secret, sample_bytes, None));

        // 2. Invalid signature on HTTP webhook handler -> 401 Unauthorized
        let mut bad_headers = HeaderMap::new();
        bad_headers.insert("Linear-Signature", "0000".parse().unwrap());
        let unauth_resp = linear_webhook(
            State(state.clone()),
            bad_headers,
            Bytes::from_static(sample_bytes),
        )
        .await;
        assert_eq!(unauth_resp.status(), StatusCode::UNAUTHORIZED);

        // 3. Self-echo of our own question comment is ignored (processed: 0, still waiting)
        let self_echo_bytes = serde_json::to_vec(&json!({
            "type": "Comment",
            "action": "create",
            "data": {
                "id": "cm-question-1",
                "issueId": "iss-uuid-77",
                "body": "Should we enable SSO by default?",
                "user": { "displayName": "Leon" }
            }
        }))
        .unwrap();
        let mut echo_headers = HeaderMap::new();
        echo_headers.insert("Linear-Signature", sign_payload(&self_echo_bytes).parse().unwrap());
        let echo_resp = linear_webhook(
            State(state.clone()),
            echo_headers,
            Bytes::from(self_echo_bytes),
        )
        .await;
        assert_eq!(echo_resp.status(), StatusCode::OK);
        let echo_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(echo_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(echo_json["processed"].as_u64(), Some(0));
        assert_eq!(
            db.get_linear_awaiting_input(&awaiting.id).unwrap().unwrap().status,
            "waiting"
        );

        // 4. Real teammate reply -> marks answered, inserts linear_team_reply message, processed: 1
        let reply_bytes = serde_json::to_vec(&json!({
            "type": "Comment",
            "action": "create",
            "data": {
                "id": "cm-answer-2",
                "issueId": "iss-uuid-77",
                "body": "Yes! Enable SSO by default for enterprise orgs.",
                "user": { "displayName": "Maya" }
            }
        }))
        .unwrap();
        let mut reply_headers = HeaderMap::new();
        reply_headers.insert(
            "Linear-Signature",
            sign_payload(&reply_bytes).parse().unwrap(),
        );
        let reply_resp = linear_webhook(
            State(state.clone()),
            reply_headers.clone(),
            Bytes::from(reply_bytes.clone()),
        )
        .await;
        assert_eq!(reply_resp.status(), StatusCode::OK);
        let reply_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(reply_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(reply_json["processed"].as_u64(), Some(1));

        let updated_awaiting = db.get_linear_awaiting_input(&awaiting.id).unwrap().unwrap();
        assert_eq!(updated_awaiting.status, "answered");
        assert_eq!(updated_awaiting.response_author.as_deref(), Some("Maya"));
        assert_eq!(
            updated_awaiting.response_comment_id.as_deref(),
            Some("cm-answer-2")
        );

        let thread_msgs = db.list_thread_messages(&thread.id).unwrap();
        let team_reply_msg = thread_msgs
            .iter()
            .find(|m| {
                m.metadata
                    .as_ref()
                    .and_then(|meta| meta.get("kind"))
                    .and_then(|v| v.as_str())
                    == Some("linear_team_reply")
            })
            .expect("linear_team_reply message inserted");
        assert!(team_reply_msg.content.contains("Enable SSO by default"));

        // 5. Duplicate delivery is a no-op (processed: 0)
        let dup_resp = linear_webhook(State(state), reply_headers, Bytes::from(reply_bytes)).await;
        assert_eq!(dup_resp.status(), StatusCode::OK);
        let dup_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(dup_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(dup_json["processed"].as_u64(), Some(0));
    }

    #[tokio::test]
    async fn test_bot_webhook_auth_status_codes_and_workspace_skills_route() {
        let db = Database::open_in_memory().unwrap();
        let runs = RunManager::new(db.clone());
        let state = AppState {
            db: db.clone(),
            runs,
        };

        let secret = "bot_wh_secret_99";
        let trig = db
            .create_bot_trigger(
                "bot-builder",
                CreateBotTriggerReq {
                    name: "CI Failure Hook".into(),
                    kind: "webhook".into(),
                    enabled: true,
                    prompt_template: "Investigate CI payload: {{payload}}".into(),
                    interval_minutes: 60,
                    webhook_secret: Some(secret.into()),
                    query_type: None,
                    query_config: None,
                    only_on_change: false,
                },
            )
            .unwrap();

        let payload = br#"{"status":"failed","branch":"main"}"#;
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        let sig_hex: String = ring::hmac::sign(&key, payload)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        // 1. Direct helper checks: X-Webhook-Secret, Bearer, X-Hub-Signature-256, wrong secret
        let mut h_secret = HeaderMap::new();
        h_secret.insert("X-Webhook-Secret", secret.parse().unwrap());
        assert!(verify_bot_webhook_auth(secret, payload, &h_secret));

        let mut h_bearer = HeaderMap::new();
        h_bearer.insert(header::AUTHORIZATION, format!("Bearer {secret}").parse().unwrap());
        assert!(verify_bot_webhook_auth(secret, payload, &h_bearer));

        let mut h_hmac = HeaderMap::new();
        h_hmac.insert(
            "X-Hub-Signature-256",
            format!("sha256={sig_hex}").parse().unwrap(),
        );
        assert!(verify_bot_webhook_auth(secret, payload, &h_hmac));

        let mut h_bad = HeaderMap::new();
        h_bad.insert("X-Webhook-Secret", "wrong".parse().unwrap());
        assert!(!verify_bot_webhook_auth(secret, payload, &h_bad));

        // 2. Unauthorized -> 401
        let resp_401 = bot_trigger_webhook(
            State(state.clone()),
            Path(trig.id.clone()),
            h_bad,
            Bytes::from_static(payload),
        )
        .await;
        assert_eq!(resp_401.status(), StatusCode::UNAUTHORIZED);

        // 3. Disabled trigger -> 409 Conflict
        let _ = db
            .update_bot_trigger(
                &trig.id,
                UpdateBotTriggerReq {
                    enabled: Some(false),
                    ..Default::default()
                },
            )
            .unwrap();
        let resp_409 = bot_trigger_webhook(
            State(state.clone()),
            Path(trig.id.clone()),
            h_hmac.clone(),
            Bytes::from_static(payload),
        )
        .await;
        assert_eq!(resp_409.status(), StatusCode::CONFLICT);

        // 4. Re-enabled with valid HMAC -> 202 Accepted + job run created
        let _ = db
            .update_bot_trigger(
                &trig.id,
                UpdateBotTriggerReq {
                    enabled: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        let resp_202 = bot_trigger_webhook(
            State(state.clone()),
            Path(trig.id.clone()),
            h_hmac,
            Bytes::from_static(payload),
        )
        .await;
        assert_eq!(resp_202.status(), StatusCode::ACCEPTED);
        let body_202: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(resp_202.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(body_202["ok"].as_bool(), Some(true));
        assert_eq!(body_202["trigger_id"].as_str(), Some(trig.id.as_str()));
        assert!(body_202["run_id"].as_str().is_some());

        // 5. GET /api/skills returns workspace skills with bot_name
        let _ = db
            .create_skill(
                "bot-builder",
                CreateSkillReq {
                    name: "ship-check".into(),
                    description: "Pre-ship checklist".into(),
                    instructions: "Verify tests and build.".into(),
                },
            )
            .unwrap();
        let skills_resp = list_all_skills(State(state)).await;
        assert_eq!(skills_resp.status(), StatusCode::OK);
        let skills_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(skills_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        let arr = skills_json.as_array().unwrap();
        assert!(arr
            .iter()
            .any(|s| s["name"].as_str() == Some("ship-check") && s["bot_name"].as_str() == Some("Builder")));
    }

    #[tokio::test]
    async fn test_bot_code_routes_crud_exec_and_traversal_blocking() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };

        // 1. GET /api/bots/{id}/code returns scaffolded tree
        let tree_resp = get_bot_code_tree(State(state.clone()), Path("bot-builder".into())).await;
        assert_eq!(tree_resp.status(), StatusCode::OK);
        let tree_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(tree_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(tree_json["bot_id"].as_str(), Some("bot-builder"));
        assert!(tree_json["code_dir"].as_str().unwrap().contains("builder"));
        let files = tree_json["files"].as_array().unwrap();
        assert!(files.iter().any(|f| f["rel_path"].as_str() == Some("BOT.md")));
        assert!(files.iter().any(|f| f["rel_path"].as_str() == Some("scripts")));

        // 2. PUT /api/bots/{id}/code/file writes a new script
        let put_resp = put_bot_code_file(
            State(state.clone()),
            Path("bot-builder".into()),
            Json(WriteBotCodeFileReq {
                path: "scripts/greet.sh".into(),
                content: "#!/usr/bin/env bash\necho \"hello-from-bot-code\"\n".into(),
            }),
        )
        .await;
        assert_eq!(put_resp.status(), StatusCode::OK);
        let put_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(put_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(put_json["ok"].as_bool(), Some(true));
        assert_eq!(put_json["rel_path"].as_str(), Some("scripts/greet.sh"));

        // 3. GET /api/bots/{id}/code/file reads it back
        let get_resp = get_bot_code_file(
            State(state.clone()),
            Path("bot-builder".into()),
            Query(BotCodePathQuery {
                path: "scripts/greet.sh".into(),
            }),
        )
        .await;
        assert_eq!(get_resp.status(), StatusCode::OK);
        let get_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(get_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(get_json["content"]
            .as_str()
            .unwrap()
            .contains("hello-from-bot-code"));
        assert_eq!(get_json["truncated"].as_bool(), Some(false));

        // 4. POST /api/bots/{id}/code/exec executes script & command
        let exec_resp = exec_bot_code_route(
            State(state.clone()),
            Path("bot-builder".into()),
            Json(ExecBotCodeReq {
                path: Some("scripts/greet.sh".into()),
                command: None,
            }),
        )
        .await;
        assert_eq!(exec_resp.status(), StatusCode::OK);
        let exec_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(exec_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(exec_json["ok"].as_bool(), Some(true));
        assert_eq!(exec_json["exit_code"].as_i64(), Some(0));
        assert!(exec_json["stdout"]
            .as_str()
            .unwrap()
            .contains("hello-from-bot-code"));

        // 5. Traversal attempts rejected with 400/403
        let trav_resp = get_bot_code_file(
            State(state.clone()),
            Path("bot-builder".into()),
            Query(BotCodePathQuery {
                path: "../secret.txt".into(),
            }),
        )
        .await;
        assert!(matches!(
            trav_resp.status(),
            StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN
        ));

        let abs_resp = put_bot_code_file(
            State(state.clone()),
            Path("bot-builder".into()),
            Json(WriteBotCodeFileReq {
                path: "/tmp/pwned.txt".into(),
                content: "nope".into(),
            }),
        )
        .await;
        assert!(matches!(
            abs_resp.status(),
            StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN
        ));

        // 6. DELETE /api/bots/{id}/code/file removes the script
        let del_resp = delete_bot_code_file(
            State(state.clone()),
            Path("bot-builder".into()),
            Query(BotCodePathQuery {
                path: "scripts/greet.sh".into(),
            }),
        )
        .await;
        assert_eq!(del_resp.status(), StatusCode::OK);
        let del_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(del_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(del_json["ok"].as_bool(), Some(true));
        assert_eq!(del_json["deleted"].as_bool(), Some(true));

        let missing_resp = get_bot_code_file(
            State(state),
            Path("bot-builder".into()),
            Query(BotCodePathQuery {
                path: "scripts/greet.sh".into(),
            }),
        )
        .await;
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_swarm_decision_route_accept_and_dismiss() {
        let db = Database::open_in_memory().unwrap();
        let state = AppState {
            runs: RunManager::new(db.clone()),
            db: db.clone(),
        };

        let thread = db
            .create_thread(CreateThreadReq {
                title: "Parallel OAuth Rollout".into(),
                slug: None,
                topic: None,
                participant_ids: vec![],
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

        // 1. Invalid action -> 400
        let bad_action = decide_thread_swarm(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(SwarmDecisionReq {
                action: "invalid".into(),
            }),
        )
        .await;
        assert_eq!(bad_action.status(), StatusCode::BAD_REQUEST);

        // 2. Missing workflow/suggestion -> 400
        let no_wf = decide_thread_swarm(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(SwarmDecisionReq {
                action: "dismiss".into(),
            }),
        )
        .await;
        assert_eq!(no_wf.status(), StatusCode::BAD_REQUEST);

        // Seed workflow with a 2-track swarm suggestion
        let wf = ThreadWorkflow {
            stage: "grilling".into(),
            goal: "Roll out OAuth across backend and UI".into(),
            difficulty: "complex".into(),
            risk: "medium".into(),
            needs_grill: true,
            swarm_suggestion: Some(SwarmSuggestion {
                recommended: true,
                reason: "Backend API and frontend UI are disjoint.".into(),
                tracks: vec![
                    SwarmTrack {
                        title: "Backend OAuth routes".into(),
                        scope: Some("backend/src/routes.rs".into()),
                        model_tier: Some("neon".into()),
                    },
                    SwarmTrack {
                        title: "Frontend OAuth settings".into(),
                        scope: Some("src/lib/components/".into()),
                        model_tier: Some("hydrogen".into()),
                    },
                ],
                dismissed: false,
                accepted: false,
            }),
            ..Default::default()
        };
        db.update_thread_workflow(&thread.id, Some(&wf)).unwrap();

        // 3. Dismiss marks dismissed=true and does not start a run
        let dismiss_resp = decide_thread_swarm(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(SwarmDecisionReq {
                action: "dismiss".into(),
            }),
        )
        .await;
        assert_eq!(dismiss_resp.status(), StatusCode::OK);
        let dismiss_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(dismiss_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(dismiss_json["ok"].as_bool(), Some(true));
        assert_eq!(dismiss_json["started"].as_bool(), Some(false));
        assert_eq!(
            dismiss_json["thread"]["workflow"]["swarm_suggestion"]["dismissed"].as_bool(),
            Some(true)
        );
        assert_eq!(
            dismiss_json["thread"]["workflow"]["stage"].as_str(),
            Some("grilling")
        );

        // 4. Accept marks accepted=true, advances to implementing, seeds tasks, and kicks off run
        let accept_resp = decide_thread_swarm(
            State(state.clone()),
            Path(thread.id.clone()),
            Json(SwarmDecisionReq {
                action: "accept".into(),
            }),
        )
        .await;
        assert_eq!(accept_resp.status(), StatusCode::OK);
        let accept_json: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(accept_resp.into_body(), 1024 * 1024)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(accept_json["ok"].as_bool(), Some(true));
        assert_eq!(accept_json["started"].as_bool(), Some(true));
        assert_eq!(
            accept_json["thread"]["workflow"]["stage"].as_str(),
            Some("implementing")
        );
        assert_eq!(
            accept_json["thread"]["workflow"]["swarm_suggestion"]["accepted"].as_bool(),
            Some(true)
        );
        assert_eq!(
            accept_json["thread"]["workflow"]["swarm_suggestion"]["dismissed"].as_bool(),
            Some(false)
        );
        let tasks = accept_json["thread"]["workflow"]["tasks"]
            .as_array()
            .unwrap();
        assert_eq!(tasks.len(), 2);
        assert!(tasks[0]["title"]
            .as_str()
            .unwrap()
            .contains("Backend OAuth routes"));
        assert!(tasks[1]["title"]
            .as_str()
            .unwrap()
            .contains("Frontend OAuth settings"));

        let msgs = db.list_thread_messages(&thread.id).unwrap();
        assert!(msgs.iter().any(|m| {
            m.metadata
                .as_ref()
                .and_then(|meta| meta.get("kind"))
                .and_then(|v| v.as_str())
                == Some("swarm_accepted")
        }));
    }
}
