use crate::routes::{AppState, AuthContext};
use crate::swarm::backends;
use crate::swarm::types::{
    AddWorkerRequest, ChannelSubRequest, CreateChannelRequest, CreateSwarmRequest,
    KillMemberRequest, PostMessageRequest, SetLiveStatusRequest, SetTitleRequest, SwarmPlan,
    SwitchModelRequest,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{delete, get, patch, post, put},
    Extension, Json, Router,
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use std::convert::Infallible;
use tokio_stream::wrappers::BroadcastStream;

pub fn swarm_router() -> Router<AppState> {
    Router::new()
        .route("/api/swarms", get(list_swarms).post(create_swarm))
        .route("/api/swarms/models", get(list_models))
        .route("/api/swarms/{id}", get(get_swarm).delete(delete_swarm))
        .route("/api/swarms/{id}/stop", post(stop_swarm))
        .route("/api/swarms/{id}/overview", get(get_overview))
        .route("/api/swarms/{id}/graph", get(get_graph))
        .route("/api/swarms/{id}/title", put(put_title))
        .route("/api/swarms/{id}/status", put(put_live_status))
        .route("/api/swarms/{id}/plan", get(get_plan).put(put_plan))
        .route("/api/swarms/{id}/board", get(get_board).post(post_board))
        .route("/api/swarms/{id}/wait", get(wait_board))
        .route(
            "/api/swarms/{id}/members",
            get(get_members).post(post_member),
        )
        .route(
            "/api/swarms/{id}/members/{name}/model",
            patch(patch_member_model),
        )
        .route("/api/swarms/{id}/members/{name}", delete(delete_member))
        .route(
            "/api/swarms/{id}/channels",
            get(get_channels).post(post_channel),
        )
        .route(
            "/api/swarms/{id}/channels/{name}/subscribe",
            post(subscribe_channel),
        )
        .route(
            "/api/swarms/{id}/channels/{name}/unsubscribe",
            post(unsubscribe_channel),
        )
        .route(
            "/api/swarms/{id}/channels/{name}/archive",
            post(archive_channel),
        )
        .route("/api/swarms/{id}/events", get(sse_events))
}

fn err_resp(status: StatusCode, msg: String) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn not_found(id: &str) -> Response {
    err_resp(StatusCode::NOT_FOUND, format!("swarm '{}' not found", id))
}

#[derive(Deserialize, Default)]
struct ListSwarmsQuery {
    chat_id: Option<String>,
}

async fn list_swarms(
    State(state): State<AppState>,
    Query(q): Query<ListSwarmsQuery>,
) -> impl IntoResponse {
    Json(state.swarms.list_for_chat(q.chat_id.as_deref()))
}

async fn create_swarm(
    State(state): State<AppState>,
    auth_ext: Option<Extension<AuthContext>>,
    Json(mut req): Json<CreateSwarmRequest>,
) -> Response {
    if req.chat_id.as_deref().map(str::trim).unwrap_or("").is_empty() {
        if let Some(Extension(AuthContext::AgentSession(info))) = auth_ext {
            req.chat_id = Some(info.chat_id);
        }
    }
    match state.swarms.create_swarm(req) {
        Ok(meta) => {
            let project_id = meta
                .chat_id
                .as_deref()
                .and_then(|cid| state.db.get_chat(cid).ok().flatten())
                .and_then(|c| c.project_id);
            if let Ok(item) = crate::work::upsert_work_item(
                &state.db,
                crate::work::UpsertWorkItemReq {
                    title: if meta.title.trim().is_empty() {
                        format!("Clank {}", meta.id)
                    } else {
                        meta.title.clone()
                    },
                    project_id,
                    chat_id: meta.chat_id.clone(),
                    swarm_id: Some(meta.id.clone()),
                    owner: Some("clank".to_string()),
                    ..Default::default()
                },
            ) {
                state.events.publish(crate::ws::ServerEvent::WorkUpdated {
                    work_item_id: Some(item.id),
                });
            }
            (StatusCode::CREATED, Json(meta)).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct ModelsQuery {
    #[serde(default)]
    all: bool,
}

async fn list_models(Query(q): Query<ModelsQuery>) -> impl IntoResponse {
    Json(backends::discover_models(q.all).await)
}

async fn get_swarm(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.snapshot() {
        Ok(snap) => Json(snap).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn stop_swarm(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.swarms.stop_swarm(&id) {
        Ok(meta) => {
            if let Ok(Some(item)) = crate::work::mark_work_item_done_for_swarm(&state.db, &id) {
                state.events.publish(crate::ws::ServerEvent::WorkUpdated {
                    work_item_id: Some(item.id),
                });
            }
            Json(meta).into_response()
        }
        Err(e) => err_resp(StatusCode::NOT_FOUND, e),
    }
}

async fn delete_swarm(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.swarms.delete_swarm(&id) {
        Ok(()) => {
            if let Ok(Some(item)) = crate::work::mark_work_item_done_for_swarm(&state.db, &id) {
                state.events.publish(crate::ws::ServerEvent::WorkUpdated {
                    work_item_id: Some(item.id),
                });
            }
            Json(json!({ "deleted": true, "id": id })).into_response()
        }
        Err(e) => err_resp(StatusCode::NOT_FOUND, e),
    }
}

async fn get_overview(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.overview() {
        Ok(ov) => Json(ov).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_graph(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.graph() {
        Ok(g) => Json(g).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn put_title(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SetTitleRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = req.caller.as_deref().unwrap_or("coordinator");
    match inst.set_title(&req.title, caller) {
        Ok(meta) => {
            if let Ok(Some(existing)) = crate::work::get_work_item_by_swarm(&state.db, &id) {
                if let Ok(Some(updated)) = crate::work::update_work_item(
                    &state.db,
                    &existing.id,
                    crate::work::UpdateWorkItemReq {
                        title: Some(meta.title.clone()),
                        ..Default::default()
                    },
                ) {
                    state.events.publish(crate::ws::ServerEvent::WorkUpdated {
                        work_item_id: Some(updated.id),
                    });
                }
            }
            Json(meta).into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn put_live_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SetLiveStatusRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = req.caller.as_deref().unwrap_or("coordinator");
    match inst.set_live_status(&req.text, caller) {
        Ok(meta) => Json(meta).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_plan(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    Json(inst.store.get_plan()).into_response()
}

async fn put_plan(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(plan): Json<SwarmPlan>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.set_plan(plan) {
        Ok(ov) => Json(ov).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct BoardQuery {
    since: Option<i64>,
    seqs: Option<String>,
    channel: Option<String>,
    author: Option<String>,
    search: Option<String>,
    limit: Option<usize>,
    #[serde(rename = "as")]
    as_member: Option<String>,
}

async fn get_board(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BoardQuery>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };

    let parsed_seqs: Option<Vec<i64>> = q.seqs.as_ref().map(|s| {
        s.split(',')
            .filter_map(|part| part.trim().trim_start_matches('#').parse::<i64>().ok())
            .collect()
    });

    let allowed_channels = if q.channel.is_none() {
        match q.as_member.as_deref() {
            Some(m) if m != "coordinator" && m != "monitor" => inst
                .store
                .get_member(m)
                .ok()
                .flatten()
                .map(|mem| mem.channels),
            _ => None,
        }
    } else {
        None
    };

    match inst.store.read_board(
        q.since,
        parsed_seqs.as_deref(),
        q.channel.as_deref(),
        allowed_channels.as_deref(),
        q.author.as_deref(),
        q.search.as_deref(),
        q.limit,
    ) {
        Ok(msgs) => {
            if let (Some(as_m), Some(last)) = (q.as_member.as_deref(), msgs.last()) {
                if as_m != "coordinator" {
                    let _ = inst.store.update_member_read_seq(as_m, last.seq);
                }
            }
            Json(json!({
                "head_seq": inst.store.head_seq(),
                "messages": msgs
            }))
            .into_response()
        }
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn post_board(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PostMessageRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.post_message(&req.author, req.channel.as_deref(), &req.text) {
        Ok(msg) => (StatusCode::CREATED, Json(msg)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct WaitQuery {
    #[serde(default)]
    since: i64,
    #[serde(rename = "as", default = "default_coordinator")]
    as_member: String,
    #[serde(default = "default_true")]
    mentions_only: bool,
    #[serde(default = "default_timeout")]
    timeout: u64,
}

fn default_coordinator() -> String {
    "coordinator".to_string()
}
fn default_true() -> bool {
    true
}
fn default_timeout() -> u64 {
    60
}

async fn wait_board(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<WaitQuery>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst
        .wait_for_board(q.since, &q.as_member, q.mentions_only, q.timeout)
        .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
struct MembersQuery {
    #[serde(default = "default_true")]
    include_killed: bool,
}

async fn get_members(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<MembersQuery>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.store.list_members(q.include_killed) {
        Ok(members) => Json(json!({
            "head_seq": inst.store.head_seq(),
            "members": members
        }))
        .into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_member(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddWorkerRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.add_workers(req) {
        Ok(resp) => (StatusCode::CREATED, Json(resp)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn patch_member_model(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
    Json(req): Json<SwitchModelRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = req.caller.as_deref().unwrap_or("coordinator");
    match inst.switch_model(
        &name,
        &req.model,
        req.backend,
        req.effort.as_deref(),
        req.reason.as_deref(),
        caller,
    ) {
        Ok(member) => Json(member).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn delete_member(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
    body: Option<Json<KillMemberRequest>>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = body
        .as_ref()
        .and_then(|b| b.caller.as_deref())
        .unwrap_or("coordinator");
    match inst.kill_member(&name, caller) {
        Ok(killed) => Json(json!({ "killed": killed })).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_channels(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.store.list_channels() {
        Ok(chs) => Json(chs).into_response(),
        Err(e) => err_resp(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn post_channel(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CreateChannelRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = req.caller.as_deref().unwrap_or("coordinator");
    match inst.create_channel(&req.name, &req.topic, caller) {
        Ok(ch) => (StatusCode::CREATED, Json(ch)).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn subscribe_channel(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
    Json(req): Json<ChannelSubRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = req.caller.as_deref().unwrap_or("coordinator");
    match inst.subscribe_channel(&name, &req.member, caller) {
        Ok(ch) => Json(ch).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn unsubscribe_channel(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
    Json(req): Json<ChannelSubRequest>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let caller = req.caller.as_deref().unwrap_or("coordinator");
    match inst.unsubscribe_channel(&name, &req.member, caller) {
        Ok(ch) => Json(ch).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn archive_channel(
    State(state): State<AppState>,
    Path((id, name)): Path<(String, String)>,
) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    match inst.archive_channel(&name) {
        Ok(ch) => Json(ch).into_response(),
        Err(e) => err_resp(StatusCode::BAD_REQUEST, e),
    }
}

async fn sse_events(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(inst) = state.swarms.get(&id) else {
        return not_found(&id);
    };
    let rx = inst.local_events.subscribe();
    let initial = inst.snapshot().ok().map(|snap| {
        let data = json!({ "type": "snapshot", "snapshot": snap }).to_string();
        Ok::<Event, Infallible>(Event::default().event("swarm").data(data))
    });
    let live = BroadcastStream::new(rx).filter_map(|item| async move {
        match item {
            Ok(ev) => {
                let data = serde_json::to_string(&ev).ok()?;
                Some(Ok(Event::default().event("swarm").data(data)))
            }
            Err(_) => None,
        }
    });
    let stream = futures_util::stream::iter(initial.into_iter()).chain(live);
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}
