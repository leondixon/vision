use crate::routes::{AppState, AuthContext};
use crate::team::auth::{self as team_auth, TeamPrincipal};
use crate::team::builder;
use crate::team::db::{self as team_db, DeletePersonaError};
use crate::team::models::{
    default_routing_mode, is_valid_card_action_type, is_valid_card_kind, is_valid_persona_runtime,
    is_valid_routing_mode, is_valid_trigger_source, normalize_and_validate_cron_expr,
    normalize_and_validate_event_subscriptions, normalize_persona_avatar, CreatePersonaReq,
    CreateTeamMessageReq, CreateTeamMessageResponse, NewActionCard, PersonaBuilderChatReq,
    PersonaPostReq, TeamStateResponse, TeamWsEvent, TriggerPersonaReq, UpdateCardStatusReq,
    UpdatePersonaReq, UpsertChatOutcomeReq,
};
use crate::ws::ServerEvent;
use axum::{
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;

const MAX_TRIGGER_EVENT_CHARS: usize = 4000;
const MAX_TRIGGER_PAYLOAD_BYTES: usize = 32 * 1024; // 32 KiB
const MAX_POST_TEXT_CHARS: usize = 8000;

#[derive(Debug, Deserialize)]
struct ListTriggersQuery {
    limit: Option<usize>,
}

pub fn team_router() -> Router<AppState> {
    Router::new()
        .route("/api/team/state", get(get_team_state))
        .route("/api/team/personas", post(create_persona))
        .route(
            "/api/team/persona-builder/chat",
            post(persona_builder_chat),
        )
        .route(
            "/api/team/personas/{id}",
            patch(update_persona).delete(delete_persona),
        )
        .route("/api/team/personas/{id}/run", post(run_persona))
        .route("/api/team/personas/{id}/trigger", post(trigger_persona))
        .route("/api/team/personas/{id}/triggers", get(list_persona_triggers))
        .route("/api/team/personas/{id}/post", post(post_as_persona))
        .route("/api/team/personas/{id}/stop", post(stop_persona))
        .route("/api/team/run", post(run_all_personas))
        .route("/api/team/messages", post(create_team_message))
        .route("/api/team/cards/{id}/status", post(update_card_status))
        .route("/api/team/chat-outcomes", post(upsert_chat_outcome))
        .route("/api/team/linear/scan", post(scan_linear_for_team))
        .route("/api/team/reset", post(reset_team))
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn validate_acp_agent(state: &AppState, runtime: &str, agent_id: Option<&str>) -> Result<(), String> {
    if runtime != "acp" {
        return Ok(());
    }
    let aid = agent_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "agent_id is required when runtime is 'acp'".to_string())?;
    let Some(agent) = state.agents.get(aid) else {
        return Err(format!("Unknown agent_id '{aid}'"));
    };
    if !agent.enabled {
        return Err(format!("Agent '{aid}' is disabled"));
    }
    Ok(())
}

async fn load_state_response(state: &AppState) -> Result<TeamStateResponse, String> {
    let personas = state
        .team
        .hydrate_personas(team_db::list_personas(&state.db)?);
    let messages = team_db::list_messages(&state.db)?;
    let chat_outcomes = team_db::list_chat_outcomes(&state.db)?;
    let runner = state.team.runner_info().await;
    Ok(TeamStateResponse {
        personas,
        messages,
        chat_outcomes,
        runner,
    })
}

async fn get_team_state(State(state): State<AppState>) -> Response {
    match load_state_response(&state).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn persona_builder_chat(
    State(state): State<AppState>,
    Json(req): Json<PersonaBuilderChatReq>,
) -> Response {
    match builder::handle_builder_chat(&state, req).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn create_persona(
    State(state): State<AppState>,
    Json(req): Json<CreatePersonaReq>,
) -> Response {
    let runtime = req
        .runtime
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "llm".to_string());
    if !is_valid_persona_runtime(&runtime) {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("Invalid persona runtime '{runtime}': expected 'llm', 'acp', or 'cursor'"),
        );
    }
    let routing_mode = req
        .routing_mode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(default_routing_mode);
    if !is_valid_routing_mode(&routing_mode) {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("Invalid routing_mode '{routing_mode}': expected 'auto' or 'pinned'"),
        );
    }
    if let Err(e) = validate_acp_agent(&state, &runtime, req.agent_id.as_deref()) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = normalize_persona_avatar(req.avatar.as_deref()) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = normalize_and_validate_cron_expr(req.cron_expr.as_deref()) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    if let Some(ref subs) = req.event_subscriptions {
        if let Err(e) = normalize_and_validate_event_subscriptions(subs.clone()) {
            return err_resp(StatusCode::BAD_REQUEST, e);
        }
    }

    match team_db::create_persona(&state.db, req) {
        Ok(persona) => {
            if let Err(e) = state.team.sync_persona_workspace(&state, &persona) {
                eprintln!(
                    "Warning: failed to sync workspace for new persona '{}': {e}",
                    persona.id
                );
            }
            let persona = state.team.hydrate_persona(persona);
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                    persona: persona.clone(),
                }));
            (StatusCode::CREATED, Json(persona)).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn update_persona(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePersonaReq>,
) -> Response {
    let existing = match team_db::get_persona(&state.db, &id) {
        Ok(Some(p)) => p,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let next_runtime = match req.runtime.as_deref().map(str::trim) {
        Some(r) => {
            let norm = r.to_ascii_lowercase();
            if !is_valid_persona_runtime(&norm) {
                return err_resp(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid persona runtime '{norm}': expected 'llm', 'acp', or 'cursor'"),
                );
            }
            norm
        }
        None => existing.runtime.clone(),
    };

    let next_agent_id: Option<String> = match &req.agent_id {
        Some(opt) => opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        None => existing.agent_id.clone(),
    };

    if let Err(e) = validate_acp_agent(&state, &next_runtime, next_agent_id.as_deref()) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    if let Err(e) = normalize_persona_avatar(req.avatar.as_deref()) {
        return err_resp(StatusCode::BAD_REQUEST, e);
    }
    if let Some(ref cron_opt) = req.cron_expr {
        if let Err(e) = normalize_and_validate_cron_expr(cron_opt.as_deref()) {
            return err_resp(StatusCode::BAD_REQUEST, e);
        }
    }
    if let Some(ref subs) = req.event_subscriptions {
        if let Err(e) = normalize_and_validate_event_subscriptions(subs.clone()) {
            return err_resp(StatusCode::BAD_REQUEST, e);
        }
    }
    if let Some(ref raw_rm) = req.routing_mode {
        let norm = raw_rm.trim().to_ascii_lowercase();
        if !is_valid_routing_mode(&norm) {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!("Invalid routing_mode '{norm}': expected 'auto' or 'pinned'"),
            );
        }
    }

    let runtime_changed = existing.runtime != next_runtime;

    match team_db::update_persona(&state.db, &id, req) {
        Ok(Some(persona)) => {
            if runtime_changed {
                state
                    .acp_manager
                    .evict_chat_sessions(&format!("team:{id}"))
                    .await;
            }
            if let Err(e) = state.team.sync_persona_workspace(&state, &persona) {
                eprintln!(
                    "Warning: failed to sync workspace for updated persona '{}': {e}",
                    persona.id
                );
            }
            let persona = state.team.hydrate_persona(persona);
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                    persona: persona.clone(),
                }));
            Json(persona).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_persona(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match team_db::delete_persona(&state.db, &id) {
        Ok(()) => {
            state.team.cleanup_deleted_persona(&state, &id).await;
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaDeleted {
                    persona_id: id,
                }));
            Json(json!({ "deleted": true })).into_response()
        }
        Err(DeletePersonaError::NotFound) => {
            err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found"))
        }
        Err(DeletePersonaError::IsBuiltin) => err_resp(
            StatusCode::BAD_REQUEST,
            "Built-in personas cannot be deleted".to_string(),
        ),
        Err(DeletePersonaError::Db(e)) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn trigger_persona(
    State(state): State<AppState>,
    Path(id): Path<String>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(req): Json<TriggerPersonaReq>,
) -> Response {
    let caller = team_auth::principal(auth_ext);
    if !caller.can_trigger(&id) {
        return err_resp(
            StatusCode::FORBIDDEN,
            format!("Automation token cannot trigger persona '{id}'"),
        );
    }
    if caller.is_self_trigger(&id) {
        return err_resp(
            StatusCode::CONFLICT,
            format!("Persona '{id}' cannot trigger itself"),
        );
    }

    let event = req.event.trim().to_string();
    if event.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Trigger event is required".to_string());
    }
    if event.chars().count() > MAX_TRIGGER_EVENT_CHARS {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("Trigger event exceeds {MAX_TRIGGER_EVENT_CHARS} characters"),
        );
    }

    let source = req
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "manual".to_string());
    if !is_valid_trigger_source(&source) {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("Invalid trigger source '{source}': must match ^[a-z0-9_-]{{1,64}}$"),
        );
    }

    if let Some(ref payload) = req.payload {
        match serde_json::to_vec(payload) {
            Ok(bytes) if bytes.len() > MAX_TRIGGER_PAYLOAD_BYTES => {
                return err_resp(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "Trigger payload exceeds {} bytes (got {} bytes)",
                        MAX_TRIGGER_PAYLOAD_BYTES,
                        bytes.len()
                    ),
                );
            }
            Err(e) => {
                return err_resp(StatusCode::BAD_REQUEST, format!("Invalid payload JSON: {e}"));
            }
            _ => {}
        }
    }

    let persona = match team_db::get_persona(&state.db, &id) {
        Ok(Some(p)) => p,
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if !persona.enabled {
        return err_resp(
            StatusCode::CONFLICT,
            format!("Persona '{id}' is disabled"),
        );
    }

    if !state.team.check_and_record_trigger_rate(&id) {
        return err_resp(
            StatusCode::TOO_MANY_REQUESTS,
            format!("Rate limit exceeded for persona '{id}' (max 30 triggers/minute)"),
        );
    }

    match state.team.enqueue_trigger(
        state.clone(),
        persona,
        event,
        source,
        req.payload,
        req.dedupe_key,
    ) {
        Ok(resp) => (StatusCode::ACCEPTED, Json(resp)).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// Internal helper for trusted backend integrations (e.g., Grok Bot callbacks)
/// to trigger an enabled TeamPersona through the exact same DB / runner / WS path.
/// Returns `Ok(Some(trigger_id))` if enqueued/deduped, or `Ok(None)` if the persona
/// does not exist or is disabled.
pub(crate) fn trigger_persona_internal(
    state: &AppState,
    persona_id: &str,
    event: String,
    source: String,
    payload: Option<serde_json::Value>,
    dedupe_key: Option<String>,
) -> Result<Option<String>, String> {
    if let Some(ref p) = payload {
        let bytes = serde_json::to_vec(p).map_err(|e| format!("Invalid payload JSON: {e}"))?;
        if bytes.len() > MAX_TRIGGER_PAYLOAD_BYTES {
            return Err(format!(
                "Trigger payload exceeds {} bytes (got {} bytes)",
                MAX_TRIGGER_PAYLOAD_BYTES,
                bytes.len()
            ));
        }
    }
    let Some(persona) = team_db::get_persona(&state.db, persona_id)? else {
        return Ok(None);
    };
    if !persona.enabled {
        return Ok(None);
    }
    if !state.team.check_and_record_trigger_rate(persona_id) {
        return Err(format!(
            "Rate limit exceeded for persona '{persona_id}' (max 30 triggers/minute)"
        ));
    }
    let resp = state.team.enqueue_trigger(
        state.clone(),
        persona,
        event,
        source,
        payload,
        dedupe_key,
    )?;
    Ok(Some(resp.trigger_id))
}

async fn list_persona_triggers(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ListTriggersQuery>,
) -> Response {
    match team_db::get_persona(&state.db, &id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    let limit = query.limit.unwrap_or(20).clamp(1, 200);
    match team_db::list_triggers(&state.db, &id, limit) {
        Ok(triggers) => Json(triggers).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_as_persona(
    State(state): State<AppState>,
    Path(id): Path<String>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(req): Json<PersonaPostReq>,
) -> Response {
    let caller = team_auth::principal(auth_ext);
    if !caller.can_post_as(&id) {
        return err_resp(
            StatusCode::FORBIDDEN,
            format!("Caller is not allowed to post as persona '{id}'"),
        );
    }

    match team_db::get_persona(&state.db, &id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }

    let text = req.text.trim();
    if text.chars().count() > MAX_POST_TEXT_CHARS {
        return err_resp(
            StatusCode::BAD_REQUEST,
            format!("Post text exceeds {MAX_POST_TEXT_CHARS} characters"),
        );
    }
    if text.is_empty() && req.action_card.is_none() {
        return err_resp(
            StatusCode::BAD_REQUEST,
            "Post text is required when action_card is not provided".to_string(),
        );
    }

    let new_card = if let Some(card_req) = req.action_card {
        let ref_code = card_req.ref_code.trim().to_uppercase();
        if ref_code.is_empty() {
            return err_resp(
                StatusCode::BAD_REQUEST,
                "action_card.ref_code is required".to_string(),
            );
        }
        let title = card_req.title.trim().to_string();
        if title.is_empty() {
            return err_resp(
                StatusCode::BAD_REQUEST,
                "action_card.title is required".to_string(),
            );
        }
        let kind = card_req.kind.trim().to_ascii_lowercase();
        if !is_valid_card_kind(&kind) {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!("Invalid action_card.kind '{kind}': expected linear, pr, qa, or chat"),
            );
        }
        let action_type = card_req.action_type.trim().to_ascii_lowercase();
        if !is_valid_card_action_type(&action_type) {
            return err_resp(
                StatusCode::BAD_REQUEST,
                format!(
                    "Invalid action_card.action_type '{action_type}': expected start_chat, open_chat, open_url, or confirm"
                ),
            );
        }

        let project_id = card_req
            .project_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref pid) = project_id {
            match state.db.get_project(pid) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return err_resp(
                        StatusCode::BAD_REQUEST,
                        format!("Unknown project_id '{pid}'"),
                    );
                }
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
            }
        }

        let agent_id = card_req
            .agent_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref aid) = agent_id {
            if state.agents.get(aid).is_none() {
                return err_resp(
                    StatusCode::BAD_REQUEST,
                    format!("Unknown agent_id '{aid}'"),
                );
            }
        }

        let url = card_req
            .url
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref u) = url {
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return err_resp(
                    StatusCode::BAD_REQUEST,
                    "action_card.url must start with http:// or https://".to_string(),
                );
            }
        }

        match team_db::find_card_id_by_ref_code(&state.db, &ref_code) {
            Ok(Some(existing_card_id)) => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": format!("Action card with ref_code '{ref_code}' already exists"),
                        "card_id": existing_card_id
                    })),
                )
                    .into_response();
            }
            Ok(None) => {}
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        }

        Some(NewActionCard {
            id: None,
            kind,
            ref_code,
            title,
            summary: card_req.summary.trim().to_string(),
            tags: card_req
                .tags
                .into_iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect(),
            suggested_prompt: card_req.suggested_prompt.trim().to_string(),
            context_item: card_req.context_item,
            action_type,
            action_label: card_req
                .action_label
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            project_id,
            branch: card_req
                .branch
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            use_worktree: card_req.use_worktree,
            agent_id,
            model: card_req
                .model
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            url,
            target_chat_id: card_req
                .target_chat_id
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        })
    } else {
        None
    };

    let msg = match team_db::create_message(&state.db, "persona", Some(&id), text, new_card) {
        Ok(m) => m,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if caller.is_same_persona(&id) {
        state.team.mark_turn_posted(&id, &msg.id);
    }

    if let Some(trg_id) = req
        .reply_to_trigger_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = team_db::set_trigger_message_id(&state.db, trg_id, &id, &msg.id);
    }

    state
        .events
        .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
            message: msg.clone(),
        }));

    (StatusCode::CREATED, Json(msg)).into_response()
}

async fn stop_persona(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match team_db::get_persona(&state.db, &id) {
        Ok(Some(_)) => {}
        Ok(None) => return err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
    let stopped = state.team.stop_persona(&id);
    Json(json!({ "stopped": stopped })).into_response()
}

async fn create_team_message(
    State(state): State<AppState>,
    Json(req): Json<CreateTeamMessageReq>,
) -> Response {
    let text = req.text.trim();
    if text.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Message text is required".to_string());
    }

    let requested_persona_id = req
        .persona_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"));

    let target_persona = state
        .team
        .resolve_reply_persona(&state.db, requested_persona_id, text);

    let user_msg_persona_id = requested_persona_id.map(|req_id| {
        target_persona
            .as_ref()
            .map(|p| p.id.as_str())
            .unwrap_or(req_id)
    });

    let user_message =
        match team_db::create_message(&state.db, "user", user_msg_persona_id, text, None) {
            Ok(msg) => msg,
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };

    state
        .events
        .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
            message: user_message.clone(),
        }));

    let reply_pending = if let Some(persona) = target_persona {
        state
            .team
            .spawn_reply_task(state.clone(), persona, text.to_string());
        true
    } else {
        false
    };

    Json(CreateTeamMessageResponse {
        user_message,
        reply_pending,
    })
    .into_response()
}

async fn update_card_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(req): Json<UpdateCardStatusReq>,
) -> Response {
    let caller = team_auth::principal(auth_ext);
    let next_status = req.status.trim();

    if caller != TeamPrincipal::Ui {
        if next_status == "approved" {
            return err_resp(
                StatusCode::FORBIDDEN,
                "Only UI clients may approve action cards".to_string(),
            );
        }
        if next_status == "dismissed" {
            match team_db::get_card(&state.db, &id) {
                Ok(Some(existing)) if existing.action_type == "confirm" => {
                    return err_resp(
                        StatusCode::FORBIDDEN,
                        "Only UI clients may dismiss confirm action cards".to_string(),
                    );
                }
                Ok(None) => {
                    return err_resp(StatusCode::NOT_FOUND, format!("Action card '{id}' not found"));
                }
                Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
                _ => {}
            }
        }
    }

    match team_db::update_card_status_returning_prev(&state.db, &id, next_status, req.started_chat_id)
    {
        Ok(Some((card, prev_status))) => {
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::CardUpdated {
                    card: card.clone(),
                }));

            // Confirm-card transition triggers the owning persona (atomic prev_status check).
            if card.action_type == "confirm"
                && matches!(card.status.as_str(), "approved" | "dismissed")
                && prev_status != card.status
            {
                if let Ok(Some(owner_pid)) = team_db::get_card_owner_persona_id(&state.db, &card.id)
                {
                    if let Ok(Some(persona)) = team_db::get_persona(&state.db, &owner_pid) {
                        if persona.enabled {
                            let event = format!("Card {} {} by user", card.ref_code, card.status);
                            let payload = Some(json!({ "card": &card }));
                            let _ = state.team.enqueue_trigger(
                                state.clone(),
                                persona,
                                event,
                                "card".to_string(),
                                payload,
                                None,
                            );
                        }
                    }
                }
            }

            Json(card).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, format!("Action card '{id}' not found")),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn run_persona(
    State(state): State<AppState>,
    Path(id): Path<String>,
    auth_ext: Option<Extension<AuthContext>>,
) -> Response {
    let caller = team_auth::principal(auth_ext);
    if !caller.can_trigger(&id) {
        return err_resp(
            StatusCode::FORBIDDEN,
            format!("Automation token cannot run persona '{id}'"),
        );
    }
    if caller.is_self_trigger(&id) {
        return err_resp(
            StatusCode::CONFLICT,
            format!("Persona '{id}' cannot trigger itself"),
        );
    }
    if caller != TeamPrincipal::Ui {
        let persona = match team_db::get_persona(&state.db, &id) {
            Ok(Some(p)) => p,
            Ok(None) => return err_resp(StatusCode::NOT_FOUND, format!("Persona '{id}' not found")),
            Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        if !persona.enabled {
            return err_resp(StatusCode::CONFLICT, format!("Persona '{id}' is disabled"));
        }
        if !state.team.check_and_record_trigger_rate(&id) {
            return err_resp(
                StatusCode::TOO_MANY_REQUESTS,
                format!("Rate limit exceeded for persona '{id}' (max 30 triggers/minute)"),
            );
        }
    }

    match state
        .team
        .trigger_persona_check(state.clone(), id.clone(), true)
        .await
    {
        Ok(started) => Json(json!({ "started": started, "persona_id": id })).into_response(),
        Err(e) if e.contains("not found") => err_resp(StatusCode::NOT_FOUND, e),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn run_all_personas(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
) -> Response {
    let caller = team_auth::principal(auth_ext);
    let personas = match team_db::list_personas(&state.db) {
        Ok(p) => p,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let mut started_ids = Vec::new();
    for p in personas.into_iter().filter(|p| p.enabled) {
        if !caller.can_trigger(&p.id) || caller.is_self_trigger(&p.id) {
            continue;
        }
        if caller != TeamPrincipal::Ui && !state.team.check_and_record_trigger_rate(&p.id) {
            continue;
        }
        if let Ok(true) = state
            .team
            .trigger_persona_check(state.clone(), p.id.clone(), true)
            .await
        {
            started_ids.push(p.id);
        }
    }

    Json(json!({ "started": !started_ids.is_empty(), "persona_ids": started_ids })).into_response()
}

async fn upsert_chat_outcome(
    State(state): State<AppState>,
    Json(req): Json<UpsertChatOutcomeReq>,
) -> Response {
    match team_db::upsert_chat_outcome(&state.db, req) {
        Ok((outcome, updated_card)) => {
            if let Some(card) = updated_card {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::CardUpdated { card }));
            }
            if outcome.status == "completed" {
                let summary = format!("Coding chat completed: {}", outcome.title);
                let payload = json!({
                    "event": "chat.completed",
                    "chat_id": outcome.chat_id,
                    "title": outcome.title,
                    "project_name": outcome.project_name,
                    "summary": outcome.summary,
                });
                state.team.dispatch_subscribed_event(
                    &state,
                    "chat.completed",
                    summary,
                    "chat_completed".to_string(),
                    Some(payload),
                    Some(&format!("chat-completed:{}", outcome.chat_id)),
                    None,
                );
            }
            Json(outcome).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn reset_team(State(state): State<AppState>) -> Response {
    if let Err(e) = team_db::reset_messages_and_seed(&state.db) {
        return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    state.events.publish(ServerEvent::Team(TeamWsEvent::Reset));
    match load_state_response(&state).await {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn scan_linear_for_team(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
) -> Response {
    let principal = team_auth::principal(auth_ext);
    if !matches!(principal, TeamPrincipal::Ui) {
        return err_resp(
            StatusCode::FORBIDDEN,
            "Only UI clients can trigger a manual Linear scan".into(),
        );
    }
    match state.team.poll_linear_issue_changes(&state, true).await {
        Ok(dispatched) => Json(json!({
            "ok": true,
            "dispatched": dispatched,
        }))
        .into_response(),
        Err(msg) => err_resp(StatusCode::BAD_GATEWAY, msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp_manager::SessionTokenInfo;
    use crate::agent_registry::AgentRegistry;
    use crate::build_app;
    use crate::db::Database;
    use crate::models::CreateProjectReq;
    use axum::middleware;
    use serde_json::Value;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::net::TcpListener;

    async fn spawn_team_server(
        auth_token: &str,
    ) -> (std::net::SocketAddr, AppState, tokio::task::JoinHandle<()>) {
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

    async fn spawn_team_router_with_auth(
        state: AppState,
        injected_ctx: AuthContext,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = team_router()
            .with_state(state)
            .layer(middleware::from_fn(
                move |mut req: axum::extract::Request, next: middleware::Next| {
                    let ctx = injected_ctx.clone();
                    async move {
                        req.extensions_mut().insert(ctx);
                        next.run(req).await
                    }
                },
            ));
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (addr, handle)
    }

    fn seed_test_persona(db: &Database, name: &str, role: &str, schedule_minutes: i64) -> String {
        team_db::create_persona(
            db,
            CreatePersonaReq {
                name: name.into(),
                role: role.into(),
                system_prompt: format!("You are {name} ({role})."),
                enabled: Some(true),
                schedule_minutes: Some(schedule_minutes),
                sources: Some(vec!["chats".into()]),
                ..Default::default()
            },
        )
        .unwrap()
        .id
    }

    #[tokio::test]
    async fn test_team_rest_endpoints_auth_and_ws_events() {
        let (addr, state, handle) = spawn_team_server("team-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();
        let mut rx = state.events.subscribe();

        // Unauthorized without token
        let unauth = client
            .get(format!("{base}/api/team/state"))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        // 1. GET /api/team/state starts empty (no seeded personas or demo messages)
        let state_res: Value = client
            .get(format!("{base}/api/team/state"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(state_res["personas"].as_array().unwrap().len(), 0);
        assert_eq!(state_res["messages"].as_array().unwrap().len(), 0);
        assert!(state_res["runner"]["running_persona_ids"].is_array());

        // 2. POST /api/team/personas -> 201 (and workspace created!)
        let create_resp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("team-secret")
            .json(&json!({
                "name": "Riley Chen",
                "role": "Release",
                "system_prompt": "Track release blockers",
                "schedule_minutes": 15,
                "sources": ["linear", "chats"]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let created: Value = create_resp.json().await.unwrap();
        let custom_id = created["id"].as_str().unwrap().to_string();
        assert_eq!(created["initials"], "RC");
        assert_eq!(created["is_builtin"], false);
        assert_eq!(created["runtime"], "llm");
        let custom_ws = PathBuf::from(created["workspace_dir"].as_str().unwrap());
        assert!(custom_ws.is_absolute());
        assert!(custom_ws.join("INSTRUCTIONS.md").is_file());
        assert!(custom_ws.join(".clankers/env").is_file());
        assert!(custom_ws.join("bin/trigger").is_file());

        // 3. PATCH /api/team/personas/{id}
        let patched: Value = client
            .patch(format!("{base}/api/team/personas/{custom_id}"))
            .bearer_auth("team-secret")
            .json(&json!({ "role": "Release Eng", "enabled": false }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(patched["role"], "Release Eng");
        assert_eq!(patched["enabled"], false);

        // 4. DELETE custom -> 200 (moves workspace to .trash)
        let del_custom: Value = client
            .delete(format!("{base}/api/team/personas/{custom_id}"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(del_custom["deleted"], true);
        assert!(!custom_ws.exists());
        assert!(state.team.workspace_root().join(".trash").is_dir());

        // Create two active personas for messaging, cards, and run checks
        let eng_id = seed_test_persona(&state.db, "Devon", "Tech Lead", 60);
        let qa_id = seed_test_persona(&state.db, "Sora", "QA", 0);

        // 5. POST /api/team/messages -> user_message + reply_pending + async persona reply
        let msg_res: Value = client
            .post(format!("{base}/api/team/messages"))
            .bearer_auth("team-secret")
            .json(&json!({ "text": "@devon please review websocket reconnect reliability" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(msg_res["reply_pending"], true);
        assert_eq!(msg_res["user_message"]["author_kind"], "user");

        // Wait briefly for async persona reply to persist
        let mut saw_reply = false;
        for _ in 0..30 {
            let st: Value = client
                .get(format!("{base}/api/team/state"))
                .bearer_auth("team-secret")
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if st["messages"].as_array().unwrap().len() >= 2 {
                let last = st["messages"].as_array().unwrap().last().unwrap();
                assert_eq!(last["author_kind"], "persona");
                assert_eq!(last["persona_id"], eng_id);
                saw_reply = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(saw_reply, "expected async persona reply to persist");

        // Create two action cards for card status and outcome linkage tests
        let card1 = team_db::create_message(
            &state.db,
            "persona",
            Some(&eng_id),
            "Card 1",
            Some(NewActionCard {
                kind: "linear".into(),
                ref_code: "ENG-142".into(),
                title: "Shortcut".into(),
                ..Default::default()
            }),
        )
        .unwrap()
        .action_card
        .unwrap();
        let card2 = team_db::create_message(
            &state.db,
            "persona",
            Some(&eng_id),
            "Card 2",
            Some(NewActionCard {
                kind: "linear".into(),
                ref_code: "ENG-156".into(),
                title: "WS reconnect".into(),
                ..Default::default()
            }),
        )
        .unwrap()
        .action_card
        .unwrap();

        // 6. POST /api/team/cards/{id}/status
        let card_res: Value = client
            .post(format!("{base}/api/team/cards/{}/status", card1.id))
            .bearer_auth("team-secret")
            .json(&json!({ "status": "dismissed" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(card_res["status"], "dismissed");

        // 7. POST /api/team/chat-outcomes (marks linked card started)
        let outcome_res: Value = client
            .post(format!("{base}/api/team/chat-outcomes"))
            .bearer_auth("team-secret")
            .json(&json!({
                "chat_id": "local-chat-99",
                "title": "Fix WS reconnect",
                "project_name": "Clankers",
                "status": "started",
                "card_id": card2.id
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(outcome_res["chat_id"], "local-chat-99");
        let card_156 = team_db::get_card(&state.db, &card2.id).unwrap().unwrap();
        assert_eq!(card_156.status, "started");
        assert_eq!(card_156.started_chat_id.as_deref(), Some("local-chat-99"));

        // 8. POST /api/team/personas/{qa_id}/run & POST /api/team/run
        let run_one: Value = client
            .post(format!("{base}/api/team/personas/{qa_id}/run"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(run_one["started"], true);
        assert_eq!(run_one["persona_id"], qa_id);

        let run_all: Value = client
            .post(format!("{base}/api/team/run"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(run_all["persona_ids"].is_array());

        // Wait for background checks to finish before reset
        tokio::time::sleep(Duration::from_millis(150)).await;

        // 9. POST /api/team/reset clears feed without re-seeding starter messages
        let reset_res: Value = client
            .post(format!("{base}/api/team/reset"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(reset_res["messages"].as_array().unwrap().len(), 0);

        // Verify flat WS JSON payloads were broadcast on EventHub
        let mut saw_types = std::collections::HashSet::new();
        while let Ok(ev) = rx.try_recv() {
            let serialized = ev.to_ws_json().unwrap();
            let v: Value = serde_json::from_str(&serialized).unwrap();
            if let Some(t) = v["type"].as_str() {
                if t.starts_with("team_") {
                    assert!(
                        v.get("payload").is_none(),
                        "team WS event must be flat top-level JSON, got: {serialized}"
                    );
                    saw_types.insert(t.to_string());
                }
            }
        }
        for expected in [
            "team_persona_updated",
            "team_persona_deleted",
            "team_message_created",
            "team_card_updated",
            "team_runner_status",
            "team_reset",
        ] {
            assert!(
                saw_types.contains(expected),
                "expected WS event '{expected}', saw {:?}",
                saw_types
            );
        }

        handle.abort();
    }

    #[tokio::test]
    async fn test_persona_runtime_validation_trigger_limits_and_ws_events() {
        let (addr, state, handle) = spawn_team_server("secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();
        let mut rx = state.events.subscribe();

        // ACP runtime without agent_id -> 400
        let bad_acp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("secret")
            .json(&json!({
                "name": "Bad ACP",
                "role": "Bot",
                "runtime": "acp"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_acp.status(), StatusCode::BAD_REQUEST);

        // ACP runtime with unknown agent_id -> 400
        let bad_agent = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("secret")
            .json(&json!({
                "name": "Bad ACP 2",
                "role": "Bot",
                "runtime": "acp",
                "agent_id": "nonexistent-agent"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_agent.status(), StatusCode::BAD_REQUEST);

        // ACP runtime with enabled agent ("mock") -> 201
        let good_acp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("secret")
            .json(&json!({
                "name": "Mock Bot",
                "role": "Bot",
                "runtime": "acp",
                "agent_id": "mock",
                "model": "mock-default"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(good_acp.status(), StatusCode::CREATED);
        let acp_val: Value = good_acp.json().await.unwrap();
        let bot_id = acp_val["id"].as_str().unwrap().to_string();
        assert_eq!(acp_val["runtime"], "acp");
        assert_eq!(acp_val["agent_id"], "mock");

        let pm_id = seed_test_persona(&state.db, "Planner", "PM", 30);
        let qa_id = seed_test_persona(&state.db, "Tester", "QA", 0);

        // Trigger validation: empty event -> 400
        let empty_ev = client
            .post(format!("{base}/api/team/personas/{pm_id}/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "   " }))
            .send()
            .await
            .unwrap();
        assert_eq!(empty_ev.status(), StatusCode::BAD_REQUEST);

        // Trigger payload > 32 KiB -> 413
        let big_payload = "a".repeat(33 * 1024);
        let too_big = client
            .post(format!("{base}/api/team/personas/{pm_id}/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "big", "payload": { "data": big_payload } }))
            .send()
            .await
            .unwrap();
        assert_eq!(too_big.status(), StatusCode::PAYLOAD_TOO_LARGE);

        // Unknown persona -> 404
        let not_found = client
            .post(format!("{base}/api/team/personas/does-not-exist/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "ping" }))
            .send()
            .await
            .unwrap();
        assert_eq!(not_found.status(), StatusCode::NOT_FOUND);

        // Disabled persona -> 409
        let _ = client
            .patch(format!("{base}/api/team/personas/{bot_id}"))
            .bearer_auth("secret")
            .json(&json!({ "enabled": false }))
            .send()
            .await
            .unwrap();
        let disabled_trig = client
            .post(format!("{base}/api/team/personas/{bot_id}/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "wake up" }))
            .send()
            .await
            .unwrap();
        assert_eq!(disabled_trig.status(), StatusCode::CONFLICT);

        // Valid trigger on pm -> 202 + team_trigger_updated WS event + GET /triggers
        let trig_resp = client
            .post(format!("{base}/api/team/personas/{pm_id}/trigger"))
            .bearer_auth("secret")
            .json(&json!({
                "event": "Check linear backlog",
                "source": "github_webhook",
                "payload": { "repo": "clankers" }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(trig_resp.status(), StatusCode::ACCEPTED);
        let trig_val: Value = trig_resp.json().await.unwrap();
        assert_eq!(trig_val["persona_id"], pm_id);
        assert!(trig_val["trigger_id"].as_str().unwrap().starts_with("trg_"));
        assert_eq!(trig_val["runtime"], "llm");

        // Poll briefly for LLM trigger turn to finish
        let mut list_res = Value::Null;
        for _ in 0..80 {
            let res: Value = client
                .get(format!("{base}/api/team/personas/{pm_id}/triggers?limit=5"))
                .bearer_auth("secret")
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            if res
                .as_array()
                .and_then(|a| a.first())
                .and_then(|t| t["status"].as_str())
                == Some("done")
            {
                list_res = res;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(list_res.as_array().unwrap().len(), 1);
        assert_eq!(list_res[0]["source"], "github_webhook");
        assert_eq!(list_res[0]["status"], "done");

        // Rate limit: 30 triggers/minute on qa -> 31st returns 429
        let _hold = state.team.test_hold_running_slot(&qa_id);
        for i in 0..30 {
            let r = client
                .post(format!("{base}/api/team/personas/{qa_id}/trigger"))
                .bearer_auth("secret")
                .json(&json!({ "event": format!("burst {i}") }))
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::ACCEPTED, "expected 202 on call {i}");
        }
        let r31 = client
            .post(format!("{base}/api/team/personas/{qa_id}/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "burst 31" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r31.status(), StatusCode::TOO_MANY_REQUESTS);

        // POST /api/team/personas/{qa_id}/stop returns stopped: true while running
        let stop_res: Value = client
            .post(format!("{base}/api/team/personas/{qa_id}/stop"))
            .bearer_auth("secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(stop_res["stopped"], true);
        let _ = state.team.test_release_running_slot(&qa_id);

        // Verify flat team_trigger_updated WS event was emitted
        let mut saw_trigger_ws = false;
        while let Ok(ev) = rx.try_recv() {
            let raw = ev.to_ws_json().unwrap();
            let v: Value = serde_json::from_str(&raw).unwrap();
            if v["type"] == "team_trigger_updated" {
                assert!(v.get("payload").is_none());
                assert!(v["trigger"]["id"].as_str().unwrap().starts_with("trg_"));
                saw_trigger_ws = true;
            }
        }
        assert!(saw_trigger_ws, "expected team_trigger_updated WS event");

        handle.abort();
    }

    #[tokio::test]
    async fn test_persona_post_validation_duplicate_ref_and_confirm_card_trigger() {
        let (addr, state, handle) = spawn_team_server("secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // Create a real project so project_id validation can pass for valid id and fail for unknown id
        let proj = state
            .db
            .create_project(CreateProjectReq {
                name: "Clankers".into(),
                description: String::new(),
                path: Some("/tmp".into()),
                color: "#1884fc".into(),
            })
            .unwrap();

        let pm_id = seed_test_persona(&state.db, "Planner", "PM", 30);
        let eng_id = seed_test_persona(&state.db, "Reviewer", "Tech Lead", 60);

        // Empty text without card -> 400
        let bad_empty = client
            .post(format!("{base}/api/team/personas/{pm_id}/post"))
            .bearer_auth("secret")
            .json(&json!({ "text": "   " }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_empty.status(), StatusCode::BAD_REQUEST);

        // Unknown project_id -> 400
        let bad_proj = client
            .post(format!("{base}/api/team/personas/{pm_id}/post"))
            .bearer_auth("secret")
            .json(&json!({
                "text": "Card with unknown project",
                "action_card": {
                    "ref_code": "BAD-PROJ-1",
                    "title": "Bad project",
                    "project_id": "no-such-project"
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_proj.status(), StatusCode::BAD_REQUEST);

        // Unknown agent_id -> 400
        let bad_agent = client
            .post(format!("{base}/api/team/personas/{pm_id}/post"))
            .bearer_auth("secret")
            .json(&json!({
                "text": "Card with unknown agent",
                "action_card": {
                    "ref_code": "BAD-AGENT-1",
                    "title": "Bad agent",
                    "agent_id": "no-such-agent"
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_agent.status(), StatusCode::BAD_REQUEST);

        // Valid confirm card post -> 201 (even with empty text because action_card is present!)
        let post_resp = client
            .post(format!("{base}/api/team/personas/{pm_id}/post"))
            .bearer_auth("secret")
            .json(&json!({
                "text": "",
                "action_card": {
                    "kind": "pr",
                    "ref_code": "conf-101",
                    "title": "Approve migration",
                    "summary": "Ready to run schema migration",
                    "action_type": "confirm",
                    "action_label": "Approve Migration",
                    "project_id": proj.id,
                    "branch": "main",
                    "use_worktree": true,
                    "agent_id": "mock",
                    "model": "mock-default",
                    "chat_id": "existing-chat-1"
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(post_resp.status(), StatusCode::CREATED);
        let msg: Value = post_resp.json().await.unwrap();
        assert_eq!(msg["author_kind"], "persona");
        assert_eq!(msg["persona_id"], pm_id);
        let card = &msg["action_card"];
        let card_id = card["id"].as_str().unwrap().to_string();
        assert_eq!(card["ref_code"], "CONF-101"); // uppercased
        assert_eq!(card["action_type"], "confirm");
        assert_eq!(card["action_label"], "Approve Migration");
        assert_eq!(card["chat_id"], "existing-chat-1");

        // Duplicate ref_code -> 409 with card_id
        let dup_resp = client
            .post(format!("{base}/api/team/personas/{eng_id}/post"))
            .bearer_auth("secret")
            .json(&json!({
                "text": "Duplicate",
                "action_card": {
                    "ref_code": "CONF-101",
                    "title": "Duplicate card"
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(dup_resp.status(), StatusCode::CONFLICT);
        let dup_val: Value = dup_resp.json().await.unwrap();
        assert_eq!(dup_val["card_id"], card_id);

        // Approve the confirm card -> updates status AND enqueues a `source: "card"` trigger to owner
        let approve_resp = client
            .post(format!("{base}/api/team/cards/{card_id}/status"))
            .bearer_auth("secret")
            .json(&json!({ "status": "approved" }))
            .send()
            .await
            .unwrap();
        assert_eq!(approve_resp.status(), StatusCode::OK);
        let approved_card: Value = approve_resp.json().await.unwrap();
        assert_eq!(approved_card["status"], "approved");

        let mut triggers = Vec::new();
        for _ in 0..40 {
            triggers = team_db::list_triggers(&state.db, &pm_id, 10).unwrap();
            if !triggers.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].source, "card");
        assert_eq!(triggers[0].event, "Card CONF-101 approved by user");
        assert_eq!(
            triggers[0].payload.as_ref().unwrap()["card"]["id"],
            card_id
        );

        handle.abort();
    }

    #[tokio::test]
    async fn test_principal_ownership_self_trigger_and_turn_posted() {
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 47821);
        let client = reqwest::Client::new();
        let pm_id = seed_test_persona(&state.db, "Planner", "PM", 30);
        let eng_id = seed_test_persona(&state.db, "Reviewer", "Tech Lead", 60);

        // 1. Persona caller
        let persona_ctx = AuthContext::AgentSession(SessionTokenInfo {
            token: "clks_pm".into(),
            chat_id: format!("team:{pm_id}"),
            agent_id: "claude".into(),
            workspace_dir: "/tmp".into(),
            created_at: "2026-12-15T00:00:00Z".into(),
        });
        let (addr_p, h_p) = spawn_team_router_with_auth(state.clone(), persona_ctx).await;
        let base_p = format!("http://{addr_p}");

        // Self-trigger -> 409
        let self_trig = client
            .post(format!("{base_p}/api/team/personas/{pm_id}/trigger"))
            .json(&json!({ "event": "loop myself" }))
            .send()
            .await
            .unwrap();
        assert_eq!(self_trig.status(), StatusCode::CONFLICT);

        // Triggering another persona -> 202
        let other_trig = client
            .post(format!("{base_p}/api/team/personas/{eng_id}/trigger"))
            .json(&json!({ "event": "please review" }))
            .send()
            .await
            .unwrap();
        assert_eq!(other_trig.status(), StatusCode::ACCEPTED);

        // Posting as another persona -> 403
        let post_other = client
            .post(format!("{base_p}/api/team/personas/{eng_id}/post"))
            .json(&json!({ "text": "spoofed" }))
            .send()
            .await
            .unwrap();
        assert_eq!(post_other.status(), StatusCode::FORBIDDEN);

        // Posting as self -> 201 and sets turn_posted for pm
        state.team.clear_turn_posted(&pm_id);
        let post_self = client
            .post(format!("{base_p}/api/team/personas/{pm_id}/post"))
            .json(&json!({ "text": "PM self update" }))
            .send()
            .await
            .unwrap();
        assert_eq!(post_self.status(), StatusCode::CREATED);
        let posted_msg: Value = post_self.json().await.unwrap();
        assert_eq!(
            state.team.take_turn_posted(&pm_id),
            Some(Some(posted_msg["id"].as_str().unwrap().to_string()))
        );
        h_p.abort();

        // 2. Automation caller
        let auto_ctx = AuthContext::AgentSession(SessionTokenInfo {
            token: "clks_auto_pm".into(),
            chat_id: format!("team-automation:{pm_id}"),
            agent_id: "team-automation".into(),
            workspace_dir: "/tmp".into(),
            created_at: "2026-12-15T00:00:00Z".into(),
        });
        let (addr_a, h_a) = spawn_team_router_with_auth(state.clone(), auto_ctx).await;
        let base_a = format!("http://{addr_a}");

        // Automation triggering its own persona IS allowed -> 202
        let auto_self_trig = client
            .post(format!("{base_a}/api/team/personas/{pm_id}/trigger"))
            .json(&json!({ "event": "poller found alert", "source": "cron" }))
            .send()
            .await
            .unwrap();
        assert_eq!(auto_self_trig.status(), StatusCode::ACCEPTED);

        // Automation triggering another persona -> 403
        let auto_other_trig = client
            .post(format!("{base_a}/api/team/personas/{eng_id}/trigger"))
            .json(&json!({ "event": "nope" }))
            .send()
            .await
            .unwrap();
        assert_eq!(auto_other_trig.status(), StatusCode::FORBIDDEN);

        // Automation posting as its own persona -> 201 (and does NOT set turn_posted)
        state.team.clear_turn_posted(&pm_id);
        let auto_post_self = client
            .post(format!("{base_a}/api/team/personas/{pm_id}/post"))
            .json(&json!({ "text": "automation notice" }))
            .send()
            .await
            .unwrap();
        assert_eq!(auto_post_self.status(), StatusCode::CREATED);
        assert_eq!(state.team.take_turn_posted(&pm_id), None);

        // Automation posting as another persona -> 403
        let auto_post_other = client
            .post(format!("{base_a}/api/team/personas/{eng_id}/post"))
            .json(&json!({ "text": "spoofed" }))
            .send()
            .await
            .unwrap();
        assert_eq!(auto_post_other.status(), StatusCode::FORBIDDEN);

        h_a.abort();
    }

    #[tokio::test]
    async fn test_run_self_loop_rate_limit_and_confirm_card_agent_guard() {
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 47821);
        let client = reqwest::Client::new();
        let pm_id = seed_test_persona(&state.db, "Planner", "PM", 30);
        let _eng_id = seed_test_persona(&state.db, "Reviewer", "Tech Lead", 60);

        // Create a confirm card and a regular start_chat card owned by pm
        let confirm_msg = team_db::create_message(
            &state.db,
            "persona",
            Some(&pm_id),
            "Approve deploy?",
            Some(NewActionCard {
                kind: "pr".into(),
                ref_code: "GUARD-1".into(),
                title: "Confirm deploy".into(),
                action_type: "confirm".into(),
                ..Default::default()
            }),
        )
        .unwrap();
        let confirm_card_id = confirm_msg.action_card.unwrap().id;
        let start_card_id = team_db::create_message(
            &state.db,
            "persona",
            Some(&pm_id),
            "Work item",
            Some(NewActionCard {
                kind: "linear".into(),
                ref_code: "ENG-142".into(),
                title: "Start task".into(),
                action_type: "start_chat".into(),
                ..Default::default()
            }),
        )
        .unwrap()
        .action_card
        .unwrap()
        .id;

        // 1. Persona caller cannot self-loop via /run or /api/team/run and cannot approve/dismiss confirm cards
        let persona_ctx = AuthContext::AgentSession(SessionTokenInfo {
            token: "clks_pm".into(),
            chat_id: format!("team:{pm_id}"),
            agent_id: "claude".into(),
            workspace_dir: "/tmp".into(),
            created_at: "2026-12-15T00:00:00Z".into(),
        });
        let (addr_p, h_p) = spawn_team_router_with_auth(state.clone(), persona_ctx).await;
        let base_p = format!("http://{addr_p}");

        // Self /run -> 409
        let self_run = client
            .post(format!("{base_p}/api/team/personas/{pm_id}/run"))
            .send()
            .await
            .unwrap();
        assert_eq!(self_run.status(), StatusCode::CONFLICT);

        // /api/team/run skips self
        let run_all: Value = client
            .post(format!("{base_p}/api/team/run"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let ids: Vec<&str> = run_all["persona_ids"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(!ids.contains(&pm_id.as_str()), "run_all must skip calling persona");

        // Persona trying to approve its confirm card -> 403
        let approve_attempt = client
            .post(format!("{base_p}/api/team/cards/{confirm_card_id}/status"))
            .json(&json!({ "status": "approved" }))
            .send()
            .await
            .unwrap();
        assert_eq!(approve_attempt.status(), StatusCode::FORBIDDEN);

        // Persona trying to dismiss its confirm card -> 403
        let dismiss_confirm = client
            .post(format!("{base_p}/api/team/cards/{confirm_card_id}/status"))
            .json(&json!({ "status": "dismissed" }))
            .send()
            .await
            .unwrap();
        assert_eq!(dismiss_confirm.status(), StatusCode::FORBIDDEN);
        h_p.abort();

        // 2. Regular Agent caller: cannot approve/dismiss confirm cards, CAN mark start_chat started, and is rate-limited on /run
        let agent_ctx = AuthContext::AgentSession(SessionTokenInfo {
            token: "clks_agent".into(),
            chat_id: "chat-abc".into(),
            agent_id: "agy".into(),
            workspace_dir: "/tmp".into(),
            created_at: "2026-12-15T00:00:00Z".into(),
        });
        let (addr_ag, h_ag) = spawn_team_router_with_auth(state.clone(), agent_ctx).await;
        let base_ag = format!("http://{addr_ag}");

        let agent_approve = client
            .post(format!("{base_ag}/api/team/cards/{confirm_card_id}/status"))
            .json(&json!({ "status": "approved" }))
            .send()
            .await
            .unwrap();
        assert_eq!(agent_approve.status(), StatusCode::FORBIDDEN);

        let agent_dismiss_confirm = client
            .post(format!("{base_ag}/api/team/cards/{confirm_card_id}/status"))
            .json(&json!({ "status": "dismissed" }))
            .send()
            .await
            .unwrap();
        assert_eq!(agent_dismiss_confirm.status(), StatusCode::FORBIDDEN);

        // Agent marking a normal start_chat card "started" is still allowed
        let agent_start = client
            .post(format!("{base_ag}/api/team/cards/{start_card_id}/status"))
            .json(&json!({ "status": "started", "started_chat_id": "chat-abc" }))
            .send()
            .await
            .unwrap();
        assert_eq!(agent_start.status(), StatusCode::OK);

        // Agent flooding /run hits 429 after 30 calls
        let _hold = state.team.test_hold_running_slot(&pm_id);
        for i in 0..30 {
            let r = client
                .post(format!("{base_ag}/api/team/personas/{pm_id}/run"))
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::OK, "expected 200 on call {i}");
        }
        let r31 = client
            .post(format!("{base_ag}/api/team/personas/{pm_id}/run"))
            .send()
            .await
            .unwrap();
        assert_eq!(r31.status(), StatusCode::TOO_MANY_REQUESTS);
        let _ = state.team.test_release_running_slot(&pm_id);

        h_ag.abort();
    }

    #[tokio::test]
    async fn test_acp_persona_turn_error_stop_and_runtime_change_eviction() {
        // Requires compiled `clankers-mock-acp` binary (built by `cargo build --bins`).
        if crate::agent_registry::resolve_mock_acp_binary().is_none() {
            return;
        }

        let (addr, state, handle) = spawn_team_server("secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // Create an ACP persona backed by `mock`
        let created: Value = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("secret")
            .json(&json!({
                "name": "ACP Tester",
                "role": "Ops",
                "runtime": "acp",
                "agent_id": "mock",
                "model": "mock-default"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let pid = created["id"].as_str().unwrap().to_string();

        // 1. Trigger a normal ACP turn -> completes, posts reply, creates live ACP session
        let t1 = client
            .post(format!("{base}/api/team/personas/{pid}/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "Say hello from ACP", "source": "manual" }))
            .send()
            .await
            .unwrap();
        assert_eq!(t1.status(), StatusCode::ACCEPTED);

        let mut done_t1 = false;
        for _ in 0..80 {
            let trgs = team_db::list_triggers(&state.db, &pid, 5).unwrap();
            if trgs.first().map(|t| t.status.as_str()) == Some("done") {
                assert!(trgs[0].message_id.is_some());
                done_t1 = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(done_t1, "expected ACP turn to complete with status=done");
        let p_after_t1 = team_db::get_persona(&state.db, &pid).unwrap().unwrap();
        assert_eq!(p_after_t1.last_error, None);

        // Verify live ACP session exists for chat_id = "team:<pid>"
        let ws_dir = state.team.workspace_dir_string(&pid);
        assert!(
            state
                .acp_manager
                .get_live_session_id(&format!("team:{pid}"), "mock", &ws_dir)
                .await
                .is_some(),
            "expected live ACP session for team:{pid}"
        );

        // 2. Trigger an ACP error turn -> sets last_error and marks trigger failed
        let t2 = client
            .post(format!("{base}/api/team/personas/{pid}/trigger"))
            .bearer_auth("secret")
            .json(&json!({ "event": "trigger_transient_error", "source": "manual" }))
            .send()
            .await
            .unwrap();
        assert_eq!(t2.status(), StatusCode::ACCEPTED);

        let mut failed_t2 = false;
        for _ in 0..80 {
            let trgs = team_db::list_triggers(&state.db, &pid, 5).unwrap();
            if trgs.first().map(|t| t.status.as_str()) == Some("failed") {
                assert!(trgs[0].error.is_some());
                failed_t2 = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(failed_t2, "expected ACP error turn to fail");
        let p_after_err = team_db::get_persona(&state.db, &pid).unwrap().unwrap();
        assert!(p_after_err.last_error.is_some());

        // 3. Switch runtime from acp -> llm evicts live ACP sessions
        let patched: Value = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("secret")
            .json(&json!({ "runtime": "llm" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(patched["runtime"], "llm");
        assert!(
            state
                .acp_manager
                .get_live_session_id(&format!("team:{pid}"), "mock", &ws_dir)
                .await
                .is_none(),
            "expected ACP session to be evicted when runtime changes"
        );

        handle.abort();
    }

    #[tokio::test]
    async fn test_persona_avatar_routes_and_ws_broadcast() {
        use crate::team::models::VALID_PERSONA_AVATARS;

        let (addr, state, handle) = spawn_team_server("avatar-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();
        let mut rx = state.events.subscribe();

        // 1. Fresh DB starts with empty personas list
        let state_res: Value = client
            .get(format!("{base}/api/team/state"))
            .bearer_auth("avatar-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(state_res["personas"].as_array().unwrap().is_empty());

        // 2. Reject unknown avatar on POST /api/team/personas with 400
        let bad_create = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("avatar-secret")
            .json(&json!({
                "name": "Bad Droid",
                "role": "Ops",
                "avatar": "jarjar"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_create.status(), StatusCode::BAD_REQUEST);

        // 3. Create with explicit avatar -> 201 + workspace persona.json + WS event
        let create_explicit = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("avatar-secret")
            .json(&json!({
                "name": "Medic Droid",
                "role": "Support",
                "avatar": "nova"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(create_explicit.status(), StatusCode::CREATED);
        let created: Value = create_explicit.json().await.unwrap();
        let pid = created["id"].as_str().unwrap().to_string();
        assert_eq!(created["avatar"], "nova");
        let pjson: Value = serde_json::from_str(
            &std::fs::read_to_string(
                PathBuf::from(created["workspace_dir"].as_str().unwrap())
                    .join(".clankers/persona.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(pjson["avatar"], "nova");

        // 4. Create without avatar -> assigns deterministic valid default
        let create_default = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("avatar-secret")
            .json(&json!({
                "name": "Auto Droid",
                "role": "Ops"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(create_default.status(), StatusCode::CREATED);
        let default_created: Value = create_default.json().await.unwrap();
        let default_avatar = default_created["avatar"].as_str().unwrap();
        assert!(VALID_PERSONA_AVATARS.contains(&default_avatar));

        // Drain prior WS events before PATCH check
        while rx.try_recv().is_ok() {}

        // 5. Reject unknown avatar on PATCH with 400
        let bad_patch = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("avatar-secret")
            .json(&json!({ "avatar": "c3po" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_patch.status(), StatusCode::BAD_REQUEST);

        // 6. PATCH avatar -> persists, updates persona.json, broadcasts TeamWsEvent::PersonaUpdated
        let patch_resp = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("avatar-secret")
            .json(&json!({ "avatar": "roger" }))
            .send()
            .await
            .unwrap();
        assert_eq!(patch_resp.status(), StatusCode::OK);
        let patched: Value = patch_resp.json().await.unwrap();
        assert_eq!(patched["avatar"], "roger");

        let pjson_after: Value = serde_json::from_str(
            &std::fs::read_to_string(
                PathBuf::from(patched["workspace_dir"].as_str().unwrap())
                    .join(".clankers/persona.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(pjson_after["avatar"], "roger");

        let mut saw_avatar_ws = false;
        while let Ok(ev) = rx.try_recv() {
            let v: Value = serde_json::from_str(&ev.to_ws_json().unwrap()).unwrap();
            if v["type"] == "team_persona_updated"
                && v["persona"]["id"] == pid
                && v["persona"]["avatar"] == "roger"
            {
                saw_avatar_ws = true;
            }
        }
        assert!(
            saw_avatar_ws,
            "expected team_persona_updated WS event with updated avatar='roger'"
        );

        // 7. Empty string clears avatar cleanly to null
        let cleared: Value = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("avatar-secret")
            .json(&json!({ "avatar": "" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(cleared["avatar"].is_null());

        handle.abort();
    }

    #[tokio::test]
    async fn test_persona_builder_chat_route_refines_and_creates_valid_persona() {
        let (addr, _state, handle) = spawn_team_server("builder-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // Empty messages -> 400
        let bad = client
            .post(format!("{base}/api/team/persona-builder/chat"))
            .bearer_auth("builder-secret")
            .json(&json!({ "messages": [] }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), StatusCode::BAD_REQUEST);

        // Turn 1: describe desired teammate -> returns draft + suggestions
        let t1: Value = client
            .post(format!("{base}/api/team/persona-builder/chat"))
            .bearer_auth("builder-secret")
            .json(&json!({
                "session_id": "sess-1",
                "messages": [
                    { "role": "user", "content": "I want a QA teammate to check accessibility and tests" }
                ]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(t1["ready"], true);
        assert_eq!(t1["create_now"], false);
        assert!(t1["draft"]["name"].as_str().unwrap().len() > 0);
        assert!(t1["draft"]["system_prompt"].as_str().unwrap().len() > 0);

        // Turn 2: refine name + cadence
        let t2: Value = client
            .post(format!("{base}/api/team/persona-builder/chat"))
            .bearer_auth("builder-secret")
            .json(&json!({
                "session_id": "sess-1",
                "draft": t1["draft"],
                "messages": [
                    { "role": "user", "content": "I want a QA teammate to check accessibility and tests" },
                    { "role": "assistant", "content": t1["reply"] },
                    { "role": "user", "content": "Call them Juno and check every 30m" }
                ]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(t2["draft"]["name"], "Juno");
        assert_eq!(t2["draft"]["schedule_minutes"], 30);

        // Turn 3: confirm creation -> create_now = true and draft works directly with POST /api/team/personas
        let t3: Value = client
            .post(format!("{base}/api/team/persona-builder/chat"))
            .bearer_auth("builder-secret")
            .json(&json!({
                "session_id": "sess-1",
                "draft": t2["draft"],
                "messages": [
                    { "role": "user", "content": "Create this persona" }
                ]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(t3["create_now"], true);

        let create_resp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("builder-secret")
            .json(&t3["draft"])
            .send()
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let created: Value = create_resp.json().await.unwrap();
        assert_eq!(created["name"], "Juno");
        assert_eq!(created["schedule_minutes"], 30);

        handle.abort();
    }

    #[tokio::test]
    async fn test_1to1_user_message_scoping_and_all_view() {
        let (addr, state, handle) = spawn_team_server("dm-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();
        let mut rx = state.events.subscribe();

        let devon_id = seed_test_persona(&state.db, "Devon", "Tech Lead", 0);
        let sora_id = seed_test_persona(&state.db, "Sora", "QA", 0);

        // Drain seed events
        while rx.try_recv().is_ok() {}

        // 1. Direct 1:1 message targeting devon -> user_message.persona_id == devon_id
        let dm_res: Value = client
            .post(format!("{base}/api/team/messages"))
            .bearer_auth("dm-secret")
            .json(&json!({
                "text": "Check the API latency",
                "persona_id": devon_id
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(dm_res["reply_pending"], true);
        assert_eq!(dm_res["user_message"]["author_kind"], "user");
        assert_eq!(dm_res["user_message"]["persona_id"], devon_id);

        // 2. Explicit "all" view -> user_message.persona_id is null
        let all_res: Value = client
            .post(format!("{base}/api/team/messages"))
            .bearer_auth("dm-secret")
            .json(&json!({
                "text": "@sora check regression suite",
                "persona_id": "all"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(all_res["reply_pending"], true);
        assert_eq!(all_res["user_message"]["author_kind"], "user");
        assert!(all_res["user_message"]["persona_id"].is_null());

        // 3. Omitted persona_id -> user_message.persona_id is null
        let none_res: Value = client
            .post(format!("{base}/api/team/messages"))
            .bearer_auth("dm-secret")
            .json(&json!({
                "text": "General status check"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(none_res["user_message"]["author_kind"], "user");
        assert!(none_res["user_message"]["persona_id"].is_null());

        // Verify WS broadcast preserved scoped persona_id on the 1:1 user message
        let dm_msg_id = dm_res["user_message"]["id"].as_str().unwrap();
        let mut saw_scoped_ws = false;
        while let Ok(ev) = rx.try_recv() {
            let v: Value = serde_json::from_str(&ev.to_ws_json().unwrap()).unwrap();
            if v["type"] == "team_message_created"
                && v["message"]["id"] == dm_msg_id
                && v["message"]["persona_id"] == devon_id
            {
                saw_scoped_ws = true;
            }
        }
        assert!(
            saw_scoped_ws,
            "expected team_message_created WS event with scoped persona_id={devon_id}"
        );
        let _ = sora_id;

        handle.abort();
    }

    #[tokio::test]
    async fn test_persona_cron_and_event_subscriptions_routes() {
        let (addr, _state, handle) = spawn_team_server("cron-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // Reject invalid cron_expr on POST -> 400
        let bad_cron = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("cron-secret")
            .json(&json!({
                "name": "Bad Cron Bot",
                "role": "Ops",
                "cron_expr": "0 9 * *"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_cron.status(), StatusCode::BAD_REQUEST);

        // Reject invalid cron chars on POST -> 400
        let bad_chars = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("cron-secret")
            .json(&json!({
                "name": "Bad Cron Chars",
                "role": "Ops",
                "cron_expr": "0 9 * * MON"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_chars.status(), StatusCode::BAD_REQUEST);

        // Reject unknown event_subscriptions on POST -> 400
        let bad_event = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("cron-secret")
            .json(&json!({
                "name": "Bad Event Bot",
                "role": "Ops",
                "event_subscriptions": ["linear.issue", "bogus.event"]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_event.status(), StatusCode::BAD_REQUEST);

        // Create with valid cron_expr and event_subscriptions -> 201
        let create_resp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("cron-secret")
            .json(&json!({
                "name": "Morning Ops",
                "role": "SRE",
                "cron_expr": "0 9 * * 1-5",
                "event_subscriptions": ["linear.issue", "grok_bot.reply"]
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(create_resp.status(), StatusCode::CREATED);
        let created: Value = create_resp.json().await.unwrap();
        let pid = created["id"].as_str().unwrap().to_string();
        assert_eq!(created["cron_expr"], "0 9 * * 1-5");
        assert_eq!(
            created["event_subscriptions"],
            json!(["linear.issue", "grok_bot.reply"])
        );
        assert_eq!(created["status"], "online");

        // PATCH omitting cron_expr preserves existing cron_expr
        let preserved: Value = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("cron-secret")
            .json(&json!({ "role": "Staff SRE" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(preserved["cron_expr"], "0 9 * * 1-5");
        assert_eq!(
            preserved["event_subscriptions"],
            json!(["linear.issue", "grok_bot.reply"])
        );

        // PATCH with invalid cron_expr -> 400
        let bad_patch_cron = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("cron-secret")
            .json(&json!({ "cron_expr": "not a cron" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_patch_cron.status(), StatusCode::BAD_REQUEST);

        // PATCH with invalid event_subscriptions -> 400
        let bad_patch_ev = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("cron-secret")
            .json(&json!({ "event_subscriptions": ["bad.event"] }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_patch_ev.status(), StatusCode::BAD_REQUEST);

        // PATCH updating cron_expr & event_subscriptions -> 200
        let updated: Value = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("cron-secret")
            .json(&json!({
                "cron_expr": "*/15 * * * *",
                "event_subscriptions": ["chat.completed"]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(updated["cron_expr"], "*/15 * * * *");
        assert_eq!(updated["event_subscriptions"], json!(["chat.completed"]));

        // PATCH with cron_expr: null clears it cleanly via double-option
        let cleared: Value = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("cron-secret")
            .json(&json!({ "cron_expr": null, "event_subscriptions": [] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(cleared["cron_expr"].is_null());
        assert_eq!(cleared["event_subscriptions"], json!([]));

        handle.abort();
    }

    #[tokio::test]
    async fn test_acp_persona_streaming_ws_events_and_persisted_trace() {
        // Requires compiled `clankers-mock-acp` binary (built by `cargo build --bins`).
        if crate::agent_registry::resolve_mock_acp_binary().is_none() {
            return;
        }

        let (addr, state, handle) = spawn_team_server("stream-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();
        let mut rx = state.events.subscribe();

        let created: Value = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("stream-secret")
            .json(&json!({
                "name": "Stream Bot",
                "role": "Ops",
                "runtime": "acp",
                "agent_id": "mock",
                "model": "mock-default"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let pid = created["id"].as_str().unwrap().to_string();

        while rx.try_recv().is_ok() {}

        let trig_resp: Value = client
            .post(format!("{base}/api/team/personas/{pid}/trigger"))
            .bearer_auth("stream-secret")
            .json(&json!({ "event": "Inspect workspace status", "source": "user" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let trigger_id = trig_resp["trigger_id"].as_str().unwrap().to_string();

        let mut done = false;
        let mut message_id = None;
        for _ in 0..80 {
            let trgs = team_db::list_triggers(&state.db, &pid, 5).unwrap();
            if trgs.first().map(|t| t.status.as_str()) == Some("done") {
                message_id = trgs[0].message_id.clone();
                done = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(done, "expected ACP streaming turn to complete");
        let msg_id = message_id.expect("expected persisted persona message_id");

        let mut saw_delta = false;
        let mut saw_tool_call = false;
        let mut saw_thought = false;
        let mut saw_route = false;
        while let Ok(ev) = rx.try_recv() {
            let v: Value = serde_json::from_str(&ev.to_ws_json().unwrap()).unwrap();
            match v["type"].as_str() {
                Some("team_stream_delta") => {
                    assert_eq!(v["persona_id"], pid);
                    assert_eq!(v["trigger_id"], trigger_id);
                    assert!(v.get("payload").is_none());
                    saw_delta = true;
                }
                Some("team_stream_tool_call") => {
                    assert_eq!(v["persona_id"], pid);
                    assert_eq!(v["trigger_id"], trigger_id);
                    assert!(v["tool_call"]["id"].is_string());
                    saw_tool_call = true;
                }
                Some("team_stream_thought") => {
                    assert_eq!(v["persona_id"], pid);
                    assert_eq!(v["trigger_id"], trigger_id);
                    assert!(v["thought"].is_string());
                    saw_thought = true;
                }
                Some("team_stream_route") => {
                    assert_eq!(v["persona_id"], pid);
                    assert_eq!(v["trigger_id"], trigger_id);
                    assert!(v.get("payload").is_none());
                    assert!(v["route"]["intent"].is_string());
                    assert_eq!(v["route"]["agent_id"], "mock");
                    assert_eq!(v["route"]["model"], "mock-default");
                    saw_route = true;
                }
                _ => {}
            }
        }
        assert!(saw_delta, "expected team_stream_delta WS event");
        assert!(saw_tool_call, "expected team_stream_tool_call WS event");
        assert!(saw_thought, "expected team_stream_thought WS event");
        assert!(saw_route, "expected team_stream_route WS event");

        // Verify tool_calls, thoughts, and route persisted on the TeamMessageRecord
        let msgs = team_db::list_messages(&state.db).unwrap();
        let saved = msgs
            .iter()
            .find(|m| m.id == msg_id)
            .expect("persisted message should be returned by list_messages");
        assert!(
            !saved.tool_calls.is_empty(),
            "expected persisted tool_calls on persona message"
        );
        assert!(
            !saved.thoughts.is_empty(),
            "expected persisted thoughts on persona message"
        );
        let saved_route = saved
            .route
            .as_ref()
            .expect("expected persisted route on persona message");
        assert_eq!(saved_route.agent_id.as_deref(), Some("mock"));
        assert_eq!(saved_route.model.as_deref(), Some("mock-default"));

        handle.abort();
    }

    #[tokio::test]
    async fn test_persona_routing_mode_routes_validation_and_ws() {
        let (addr, state, handle) = spawn_team_server("route-secret").await;
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();
        let mut rx = state.events.subscribe();

        // Invalid routing_mode on POST -> 400
        let bad_create = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("route-secret")
            .json(&json!({
                "name": "Bad Route Bot",
                "role": "Ops",
                "routing_mode": "manual"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_create.status(), StatusCode::BAD_REQUEST);

        // Default routing_mode on POST -> 201 with "auto"
        let auto_resp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("route-secret")
            .json(&json!({
                "name": "Smart Bot",
                "role": "Assistant"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(auto_resp.status(), StatusCode::CREATED);
        let auto_bot: Value = auto_resp.json().await.unwrap();
        assert_eq!(auto_bot["routing_mode"], "auto");

        // Explicit routing_mode: "pinned" on POST -> 201 + workspace persona.json
        let pinned_resp = client
            .post(format!("{base}/api/team/personas"))
            .bearer_auth("route-secret")
            .json(&json!({
                "name": "Pinned Bot",
                "role": "Ops",
                "routing_mode": "pinned"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(pinned_resp.status(), StatusCode::CREATED);
        let pinned_bot: Value = pinned_resp.json().await.unwrap();
        let pid = pinned_bot["id"].as_str().unwrap().to_string();
        assert_eq!(pinned_bot["routing_mode"], "pinned");
        let pjson: Value = serde_json::from_str(
            &std::fs::read_to_string(
                PathBuf::from(pinned_bot["workspace_dir"].as_str().unwrap())
                    .join(".clankers/persona.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(pjson["routing_mode"], "pinned");

        while rx.try_recv().is_ok() {}

        // Invalid routing_mode on PATCH -> 400
        let bad_patch = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("route-secret")
            .json(&json!({ "routing_mode": "invalid" }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_patch.status(), StatusCode::BAD_REQUEST);

        // Valid PATCH routing_mode -> 200 + persisted + WS broadcast
        let patch_resp = client
            .patch(format!("{base}/api/team/personas/{pid}"))
            .bearer_auth("route-secret")
            .json(&json!({ "routing_mode": "auto" }))
            .send()
            .await
            .unwrap();
        assert_eq!(patch_resp.status(), StatusCode::OK);
        let patched: Value = patch_resp.json().await.unwrap();
        assert_eq!(patched["routing_mode"], "auto");

        let mut saw_ws = false;
        while let Ok(ev) = rx.try_recv() {
            let v: Value = serde_json::from_str(&ev.to_ws_json().unwrap()).unwrap();
            if v["type"] == "team_persona_updated"
                && v["persona"]["id"] == pid
                && v["persona"]["routing_mode"] == "auto"
            {
                saw_ws = true;
            }
        }
        assert!(
            saw_ws,
            "expected team_persona_updated WS event with routing_mode='auto'"
        );

        handle.abort();
    }
}
