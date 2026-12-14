use crate::routes::AppState;
use crate::team::db::{self as team_db, DeletePersonaError};
use crate::team::models::{
    CreatePersonaReq, CreateTeamMessageReq, CreateTeamMessageResponse, TeamStateResponse,
    TeamWsEvent, UpdateCardStatusReq, UpdatePersonaReq, UpsertChatOutcomeReq,
};
use crate::ws::ServerEvent;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post},
    Json, Router,
};
use serde_json::json;

pub fn team_router() -> Router<AppState> {
    Router::new()
        .route("/api/team/state", get(get_team_state))
        .route("/api/team/personas", post(create_persona))
        .route(
            "/api/team/personas/{id}",
            patch(update_persona).delete(delete_persona),
        )
        .route("/api/team/personas/{id}/run", post(run_persona))
        .route("/api/team/run", post(run_all_personas))
        .route("/api/team/messages", post(create_team_message))
        .route("/api/team/cards/{id}/status", post(update_card_status))
        .route("/api/team/chat-outcomes", post(upsert_chat_outcome))
        .route("/api/team/reset", post(reset_team))
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

async fn load_state_response(state: &AppState) -> Result<TeamStateResponse, String> {
    let personas = team_db::list_personas(&state.db)?;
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

async fn create_persona(
    State(state): State<AppState>,
    Json(req): Json<CreatePersonaReq>,
) -> Response {
    match team_db::create_persona(&state.db, req) {
        Ok(persona) => {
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
    match team_db::update_persona(&state.db, &id, req) {
        Ok(Some(persona)) => {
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

async fn create_team_message(
    State(state): State<AppState>,
    Json(req): Json<CreateTeamMessageReq>,
) -> Response {
    let text = req.text.trim();
    if text.is_empty() {
        return err_resp(StatusCode::BAD_REQUEST, "Message text is required".to_string());
    }

    let target_persona = state
        .team
        .resolve_reply_persona(&state.db, req.persona_id.as_deref(), text);

    let user_message = match team_db::create_message(&state.db, "user", None, text, None) {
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
    Json(req): Json<UpdateCardStatusReq>,
) -> Response {
    match team_db::update_card_status(&state.db, &id, &req.status, req.started_chat_id) {
        Ok(Some(card)) => {
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::CardUpdated {
                    card: card.clone(),
                }));
            Json(card).into_response()
        }
        Ok(None) => err_resp(StatusCode::NOT_FOUND, format!("Action card '{id}' not found")),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn run_persona(State(state): State<AppState>, Path(id): Path<String>) -> Response {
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

async fn run_all_personas(State(state): State<AppState>) -> Response {
    let personas = match team_db::list_personas(&state.db) {
        Ok(p) => p,
        Err(e) => return err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let mut started_ids = Vec::new();
    for p in personas.into_iter().filter(|p| p.enabled) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_registry::AgentRegistry;
    use crate::build_app;
    use crate::db::Database;
    use serde_json::Value;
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

        // 1. GET /api/team/state
        let state_res: Value = client
            .get(format!("{base}/api/team/state"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(state_res["personas"].as_array().unwrap().len(), 3);
        assert_eq!(state_res["messages"].as_array().unwrap().len(), 3);
        assert!(state_res["runner"]["running_persona_ids"].is_array());

        // 2. POST /api/team/personas -> 201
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

        // 4. DELETE builtin -> 400; DELETE custom -> 200
        let del_builtin = client
            .delete(format!("{base}/api/team/personas/pm"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap();
        assert_eq!(del_builtin.status(), StatusCode::BAD_REQUEST);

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
            if st["messages"].as_array().unwrap().len() >= 5 {
                let last = st["messages"].as_array().unwrap().last().unwrap();
                assert_eq!(last["author_kind"], "persona");
                assert_eq!(last["persona_id"], "eng");
                saw_reply = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(saw_reply, "expected async persona reply to persist");

        // 6. POST /api/team/cards/{id}/status
        let card_res: Value = client
            .post(format!("{base}/api/team/cards/card-eng-142/status"))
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
                "card_id": "card-eng-156"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(outcome_res["chat_id"], "local-chat-99");
        let card_156 = team_db::get_card(&state.db, "card-eng-156").unwrap().unwrap();
        assert_eq!(card_156.status, "started");
        assert_eq!(card_156.started_chat_id.as_deref(), Some("local-chat-99"));

        // 8. POST /api/team/personas/qa/run & POST /api/team/run
        let run_one: Value = client
            .post(format!("{base}/api/team/personas/qa/run"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(run_one["started"], true);
        assert_eq!(run_one["persona_id"], "qa");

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

        // 9. POST /api/team/reset
        let reset_res: Value = client
            .post(format!("{base}/api/team/reset"))
            .bearer_auth("team-secret")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(reset_res["messages"].as_array().unwrap().len(), 3);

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
}
