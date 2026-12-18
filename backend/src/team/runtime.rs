use crate::acp_manager::{AcpStreamEvent, AcpTurnRequest, SessionTokenStore};
use crate::models::{AgentConfig, ChatMessage, ToolCallRecord};
use crate::routes::AppState;
use crate::swarm::backends::{cursor, TurnRequest};
use crate::swarm::types::BackendKind;
use crate::team::db as team_db;
use crate::team::models::{
    NewActionCard, TeamMessageRecord, TeamPersonaRecord, TeamTriggerRecord, TeamTurnRoute,
    TeamWsEvent,
};
use crate::team::runner::TeamRunner;
use crate::ws::ServerEvent;
use chrono::Utc;
use std::env;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const DEFAULT_TURN_TIMEOUT_SECS: u64 = 900; // 15 minutes
const MAX_ENVELOPE_PAYLOAD_BYTES: usize = 8 * 1024; // 8 KiB

const CANCEL_NONE: u8 = 0;
const CANCEL_STOPPED: u8 = 1;
const CANCEL_TIMED_OUT: u8 = 2;

struct TurnOutcome {
    text: String,
    action_card: Option<NewActionCard>,
    suppress_cardless_schedule: bool,
    tool_calls: Vec<ToolCallRecord>,
    thoughts: Vec<String>,
}

pub fn filter_messages_for_persona(
    messages: Vec<TeamMessageRecord>,
    persona_id: &str,
) -> Vec<TeamMessageRecord> {
    messages
        .into_iter()
        .filter(|m| m.persona_id.as_deref() == Some(persona_id) || m.persona_id.is_none())
        .collect()
}

fn upsert_tool_call(list: &mut Vec<ToolCallRecord>, incoming: ToolCallRecord) -> ToolCallRecord {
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
        existing.clone()
    } else {
        let cloned = incoming.clone();
        list.push(incoming);
        cloned
    }
}

struct CursorTokenGuard {
    store: SessionTokenStore,
    chat_id: String,
}

impl Drop for CursorTokenGuard {
    fn drop(&mut self) {
        self.store.revoke_for_chat(&self.chat_id);
    }
}

pub fn select_default_acp_agent_id(agents: &[AgentConfig]) -> Option<String> {
    let enabled: Vec<&AgentConfig> = agents
        .iter()
        .filter(|a| a.enabled && a.id != "mock")
        .collect();
    for preferred in ["agy", "claude"] {
        if let Some(found) = enabled.iter().find(|a| a.id == preferred) {
            return Some(found.id.clone());
        }
    }
    enabled.first().map(|a| a.id.clone())
}

/// Picks the best enabled non-mock ACP agent for personal bots that don't have an explicit
/// `agent_id` configured (e.g. legacy `llm` personas), so chatting with them uses a real
/// tool-capable agent instead of a canned deterministic fallback.
pub fn resolve_default_acp_agent_id(state: &AppState) -> Option<String> {
    let agents = state.agents.list();
    select_default_acp_agent_id(&agents)
}

pub fn turn_timeout_duration() -> Duration {
    let secs = env::var("CLANKERS_TEAM_TURN_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&s| s > 0)
        .unwrap_or(DEFAULT_TURN_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

/// Reply contract: suppress automatic posting if the persona already called
/// `POST /api/team/personas/{pid}/post` during this turn, or if the trimmed
/// response is empty or literally `NO_REPLY`.
pub fn should_suppress_final_reply(final_text: &str, already_posted: bool) -> bool {
    if already_posted {
        return true;
    }
    let trimmed = final_text.trim();
    trimmed.is_empty() || trimmed == "NO_REPLY"
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}… (truncated)", &s[..end])
}

fn truncate_chars(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let mut out: String = chars[..max.saturating_sub(1)].iter().collect();
        out.push('…');
        out
    }
}

/// Resolves the model/agent route for a persona turn using `crate::team::router::route_turn`.
pub async fn resolve_turn_route(
    state: &AppState,
    runner: &TeamRunner,
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
) -> TeamTurnRoute {
    let is_pinned = persona.routing_mode.eq_ignore_ascii_case("pinned");
    let event = batch
        .first()
        .map(|t| t.event.as_str())
        .unwrap_or("");
    let trigger_source = batch
        .first()
        .map(|t| t.source.as_str())
        .unwrap_or("manual");
    let enabled_agents: Vec<AgentConfig> = state
        .agents
        .list()
        .into_iter()
        .filter(|a| a.enabled)
        .collect();

    let mut decision = crate::team::router::route_turn(
        runner.http_client(),
        runner.allow_external_llm(),
        persona,
        event,
        trigger_source,
        &enabled_agents,
        is_pinned,
    )
    .await;

    // When an `llm` bot runs with `allow_external_llm == false`, it falls back to local `run_llm_turn`,
    // so clear ACP agent/model fields rather than displaying an unused ACP pick on the reply pill.
    if persona.runtime == "llm" && !runner.allow_external_llm() {
        decision.agent_id = None;
        decision.model = None;
    }

    TeamTurnRoute {
        intent: decision.intent,
        agent_id: decision.agent_id,
        model: decision.model,
        reason: decision.reason,
        source: decision.source,
    }
}

/// Returns an optional execution hint for the resolved route.
fn resolve_route_hint(route: &TeamTurnRoute) -> Option<&'static str> {
    crate::team::router::intent_prompt_hint(&route.intent)
}

fn format_runner_working_detail(
    persona: &TeamPersonaRecord,
    route: &TeamTurnRoute,
    allow_external_llm: bool,
) -> String {
    let effective_agent: Option<&str> = match persona.runtime.as_str() {
        "acp" => Some(
            route
                .agent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    persona
                        .agent_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("acp"),
        ),
        "cursor" => Some("cursor"),
        _ if allow_external_llm => route
            .agent_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        _ => None,
    };

    let effective_model: Option<&str> = route
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if persona.runtime == "cursor" {
                persona
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            } else {
                None
            }
        });

    match (effective_agent, effective_model) {
        (Some(agent), Some(model)) => format!("{} ({agent}/{model}) is working...", persona.name),
        (Some(agent), None) => format!("{} ({agent}) is working...", persona.name),
        (None, _) => format!("{} is thinking...", persona.name),
    }
}

/// Builds the single user-message prompt envelope for an `acp` or `cursor` persona turn.
/// Supports both a single trigger and a coalesced batch of queued triggers.
pub fn build_prompt_envelope(
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    recent_messages: &[TeamMessageRecord],
    route_hint: Option<&str>,
) -> String {
    let mut out = String::new();
    if let Some(first) = batch.first() {
        if batch.len() == 1 {
            out.push_str(&format!(
                "[clankers-team-trigger id={} persona={} source={} at={}]\n",
                first.id, persona.id, first.source, first.created_at
            ));
            out.push_str(&format!("event: {}\n", first.event));
            if let Some(ref payload) = first.payload {
                let raw = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string());
                out.push_str(&format!(
                    "payload: {}\n",
                    truncate_utf8_bytes(&raw, MAX_ENVELOPE_PAYLOAD_BYTES)
                ));
            }
        } else {
            out.push_str(&format!(
                "[clankers-team-trigger id={} persona={} source={} at={} coalesced={}]\n",
                first.id,
                persona.id,
                first.source,
                first.created_at,
                batch.len()
            ));
            let mut remaining_payload_budget = MAX_ENVELOPE_PAYLOAD_BYTES;
            for (idx, trg) in batch.iter().enumerate() {
                out.push_str(&format!(
                    "event[{}] (id={} source={} at={}): {}\n",
                    idx + 1,
                    trg.id,
                    trg.source,
                    trg.created_at,
                    trg.event
                ));
                if let Some(ref payload) = trg.payload {
                    let raw = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string());
                    let slice = truncate_utf8_bytes(&raw, remaining_payload_budget.max(64));
                    remaining_payload_budget = remaining_payload_budget.saturating_sub(raw.len());
                    out.push_str(&format!("payload[{}]: {}\n", idx + 1, slice));
                }
            }
        }
    }

    if !recent_messages.is_empty() {
        out.push_str("recent team feed (last 10):\n");
        for m in recent_messages.iter().rev().take(10).rev() {
            let author = if m.author_kind == "user" {
                "user"
            } else {
                m.persona_id.as_deref().unwrap_or(&m.author_kind)
            };
            let card_note = m
                .action_card
                .as_ref()
                .map(|c| format!(" [card {} ({}): {}]", c.ref_code, c.status, c.title))
                .unwrap_or_default();
            out.push_str(&format!(
                "- {}: {}{}\n",
                author,
                truncate_chars(&m.text, 160),
                card_note
            ));
        }
    }

    let is_user_chat = batch.iter().any(|t| t.source == "user");
    if is_user_chat {
        out.push_str(
            "The user is chatting with you directly. Read INSTRUCTIONS.md and MEMORY.md, use available tools (such as `clankers grok-bot ...`, `clankers linear ...`, `clankers chats ...`, `clankers work ...`) when helpful, and reply directly and conversationally to the user.",
        );
    } else {
        out.push_str("Read INSTRUCTIONS.md and MEMORY.md before acting. Reply NO_REPLY to stay silent.");
    }
    if let Some(hint) = route_hint.map(str::trim).filter(|s| !s.is_empty()) {
        out.push('\n');
        out.push_str(hint);
    }
    out
}

fn format_tool_call_detail(persona_name: &str, tc: &ToolCallRecord) -> String {
    let title = tc.title.trim();
    if !title.is_empty() {
        format!("{persona_name}: {}", truncate_chars(title, 100))
    } else if !tc.kind.trim().is_empty() {
        format!("{persona_name}: {}", tc.kind.trim())
    } else {
        format!("{persona_name} running tool...")
    }
}

fn publish_trigger_updates(state: &AppState, triggers: &[TeamTriggerRecord]) {
    for trigger in triggers {
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::TriggerUpdated {
                trigger: trigger.clone(),
            }));
    }
}

pub async fn execute_trigger_batch(
    state: AppState,
    runner: TeamRunner,
    persona_id: String,
    batch: Vec<TeamTriggerRecord>,
    stop_rx: oneshot::Receiver<()>,
) {
    if batch.is_empty() {
        return;
    }

    let started_at = Utc::now().to_rfc3339();
    let mut updated_running = Vec::with_capacity(batch.len());
    for trg in &batch {
        if let Ok(Some(rec)) = team_db::update_trigger_status(
            &state.db,
            &trg.id,
            "running",
            Some(&started_at),
            None,
            None,
            None,
        ) {
            updated_running.push(rec);
        }
    }
    publish_trigger_updates(&state, &updated_running);

    let Some(persona) = team_db::get_persona(&state.db, &persona_id).ok().flatten() else {
        let finished_at = Utc::now().to_rfc3339();
        let mut failed = Vec::new();
        for trg in &batch {
            if let Ok(Some(rec)) = team_db::update_trigger_status(
                &state.db,
                &trg.id,
                "failed",
                None,
                Some(&finished_at),
                Some("Persona not found"),
                None,
            ) {
                failed.push(rec);
            }
        }
        publish_trigger_updates(&state, &failed);
        return;
    };

    // Ensure workspace exists and is fresh before launching turn.
    let _ = runner.sync_persona_workspace(&state, &persona);

    // Reset turn_posted tracking for this persona before turn starts.
    runner.clear_turn_posted(&persona_id);

    if let Ok(Some(updated)) =
        team_db::update_persona_run_state(&state.db, &persona_id, "running", None)
    {
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                persona: runner.hydrate_persona(updated),
            }));
    }

    let primary_trigger_id = batch
        .first()
        .map(|t| t.id.clone())
        .unwrap_or_else(|| format!("trg_{}", uuid::Uuid::new_v4()));

    let route = resolve_turn_route(&state, &runner, &persona, &batch).await;
    let route_hint = resolve_route_hint(&route);

    state
        .events
        .publish(ServerEvent::Team(TeamWsEvent::StreamRoute {
            persona_id: persona_id.clone(),
            trigger_id: primary_trigger_id,
            route: route.clone(),
        }));

    let initial_detail =
        format_runner_working_detail(&persona, &route, runner.allow_external_llm());
    state
        .events
        .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
            persona_id: persona_id.clone(),
            running: true,
            detail: Some(initial_detail),
        }));

    // Coordinate manual stop and turn timeout into a single inner cancel channel.
    let (inner_cancel_tx, inner_cancel_rx) = oneshot::channel::<()>();
    let cancel_reason = Arc::new(AtomicU8::new(CANCEL_NONE));
    let reason_watcher = cancel_reason.clone();
    let timeout_dur = turn_timeout_duration();
    let watcher_handle = tokio::spawn(async move {
        tokio::select! {
            _ = stop_rx => {
                reason_watcher.store(CANCEL_STOPPED, Ordering::SeqCst);
                let _ = inner_cancel_tx.send(());
            }
            _ = tokio::time::sleep(timeout_dur) => {
                reason_watcher.store(CANCEL_TIMED_OUT, Ordering::SeqCst);
                let _ = inner_cancel_tx.send(());
            }
        }
    });

    let turn_result = match persona.runtime.as_str() {
        "acp" => {
            run_acp_turn(
                &state,
                &runner,
                &persona,
                &batch,
                inner_cancel_rx,
                route.agent_id.clone(),
                route.model.clone(),
                route_hint,
            )
            .await
        }
        "cursor" => {
            run_cursor_persona_turn(
                &state,
                &runner,
                &persona,
                &batch,
                inner_cancel_rx,
                route.model.clone(),
                route_hint,
            )
            .await
        }
        _ => {
            let routed_acp_agent = if runner.allow_external_llm() {
                route
                    .agent_id
                    .clone()
                    .or_else(|| resolve_default_acp_agent_id(&state))
            } else {
                None
            };
            match routed_acp_agent {
                Some(aid) => {
                    run_acp_turn(
                        &state,
                        &runner,
                        &persona,
                        &batch,
                        inner_cancel_rx,
                        Some(aid),
                        route.model.clone(),
                        route_hint,
                    )
                    .await
                }
                None => run_llm_turn(&state, &runner, &persona, &batch, inner_cancel_rx).await,
            }
        }
    };

    watcher_handle.abort();

    let reason = cancel_reason.load(Ordering::SeqCst);
    let normalized_result = match turn_result {
        Ok(out) if reason == CANCEL_NONE => Ok(out),
        Err(e) if reason == CANCEL_NONE => Err(e),
        _ => match reason {
            CANCEL_STOPPED => Err("Turn cancelled by user".to_string()),
            CANCEL_TIMED_OUT => Err(format!(
                "Turn timed out after {} seconds",
                timeout_dur.as_secs()
            )),
            _ => Err("Turn cancelled".to_string()),
        },
    };

    let finished_at = Utc::now().to_rfc3339();

    match normalized_result {
        Ok(outcome) => {
            let posted_via_api = runner.take_turn_posted(&persona_id);
            let already_posted = posted_via_api.is_some();
            let mut final_message_id = posted_via_api.flatten();

            if !should_suppress_final_reply(&outcome.text, already_posted) {
                let latest_refs =
                    team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();
                let card = outcome
                    .action_card
                    .filter(|c| !latest_refs.contains(&c.ref_code.trim().to_uppercase()));

                let allow_post = !outcome.suppress_cardless_schedule || card.is_some();
                if allow_post {
                    if let Ok(msg) = team_db::create_message_full(
                        &state.db,
                        "persona",
                        Some(&persona_id),
                        outcome.text.trim(),
                        card,
                        outcome.tool_calls,
                        outcome.thoughts,
                        Some(route.clone()),
                    ) {
                        final_message_id = Some(msg.id.clone());
                        state
                            .events
                            .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
                                message: msg,
                            }));
                    }
                }
            }

            if let Ok(Some(updated)) = team_db::finish_persona_run_state_with_error(
                &state.db,
                &persona_id,
                &finished_at,
                None,
            ) {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                        persona: runner.hydrate_persona(updated),
                    }));
            }

            let mut done_triggers = Vec::with_capacity(batch.len());
            for trg in &batch {
                if let Ok(Some(rec)) = team_db::update_trigger_status(
                    &state.db,
                    &trg.id,
                    "done",
                    None,
                    Some(&finished_at),
                    None,
                    final_message_id.as_deref(),
                ) {
                    done_triggers.push(rec);
                }
            }
            publish_trigger_updates(&state, &done_triggers);
        }
        Err(err_msg) => {
            // Clear turn_posted state so nothing leaks into a subsequent turn.
            let _ = runner.take_turn_posted(&persona_id);

            if let Ok(Some(updated)) = team_db::finish_persona_run_state_with_error(
                &state.db,
                &persona_id,
                &finished_at,
                Some(&err_msg),
            ) {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                        persona: runner.hydrate_persona(updated),
                    }));
            }

            let mut failed_triggers = Vec::with_capacity(batch.len());
            for trg in &batch {
                if let Ok(Some(rec)) = team_db::update_trigger_status(
                    &state.db,
                    &trg.id,
                    "failed",
                    None,
                    Some(&finished_at),
                    Some(&err_msg),
                    None,
                ) {
                    failed_triggers.push(rec);
                }
            }
            publish_trigger_updates(&state, &failed_triggers);
        }
    }

    state
        .events
        .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
            persona_id,
            running: false,
            detail: None,
        }));
}

async fn run_llm_turn(
    state: &AppState,
    runner: &TeamRunner,
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<TurnOutcome, String> {
    let combined_event = if batch.len() == 1 {
        batch[0].event.clone()
    } else {
        batch
            .iter()
            .map(|t| format!("[{}] {}", t.source, t.event))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let is_schedule_checkin = batch.len() == 1
        && batch[0].source == "schedule"
        && batch[0].event == "Scheduled check-in";
    let is_manual_checkin = batch.len() == 1
        && batch[0].source == "manual"
        && batch[0].event == "Manual check-in";

    let user_prompt = if is_schedule_checkin || is_manual_checkin {
        None
    } else {
        Some(combined_event.as_str())
    };

    let ctx_and_out = tokio::select! {
        _ = &mut cancel_rx => {
            return Err("Turn cancelled".to_string());
        }
        out = async {
            let ctx = runner.gather_context(state, persona).await;
            runner.synthesize(persona, &ctx, user_prompt).await
        } => out
    };

    Ok(TurnOutcome {
        text: ctx_and_out.text,
        action_card: ctx_and_out.action_card,
        suppress_cardless_schedule: is_schedule_checkin,
        tool_calls: Vec::new(),
        thoughts: Vec::new(),
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_acp_turn(
    state: &AppState,
    runner: &TeamRunner,
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    cancel_rx: oneshot::Receiver<()>,
    agent_id_override: Option<String>,
    model_override: Option<String>,
    route_hint: Option<&str>,
) -> Result<TurnOutcome, String> {
    let agent_id = agent_id_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            persona
                .agent_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .ok_or_else(|| "ACP persona requires a configured agent_id".to_string())?;

    let same_agent_as_persona = persona
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        == Some(agent_id.as_str());
    let effective_model = model_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if same_agent_as_persona {
                persona
                    .model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            } else {
                None
            }
        });

    let ws_path = runner.workspace_dir_for(&persona.id)?;
    let recent_messages = filter_messages_for_persona(
        team_db::list_messages(&state.db).unwrap_or_default(),
        &persona.id,
    );
    let envelope = build_prompt_envelope(persona, batch, &recent_messages, route_hint);
    let primary_trigger_id = batch
        .first()
        .map(|t| t.id.clone())
        .unwrap_or_else(|| format!("trg_{}", uuid::Uuid::new_v4()));
    let stream_trigger_id = primary_trigger_id.clone();

    let chat_id = format!("team:{}", persona.id);
    let envelope_msg = ChatMessage {
        id: primary_trigger_id,
        chat_id: chat_id.clone(),
        role: "user".to_string(),
        content: envelope,
        model: effective_model.clone(),
        attachments: Vec::new(),
        thoughts: Vec::new(),
        tool_calls: Vec::new(),
        plan: Vec::new(),
        context_items: Vec::new(),
        created_at: Utc::now().to_rfc3339(),
    };

    let req = AcpTurnRequest {
        chat_id,
        agent_id,
        model: effective_model,
        project: None,
        workspace_override: Some(ws_path),
        branch: None,
        history: vec![envelope_msg],
        context_block: String::new(),
        settings: state.db.get_settings().unwrap_or_default(),
        attachments_dir: state.db.attachments_dir.clone(),
    };

    let (tx, mut rx) = mpsc::channel::<AcpStreamEvent>(128);
    let events = state.events.clone();
    let persona_id = persona.id.clone();
    let persona_name = persona.name.clone();

    let collect_task = tokio::spawn(async move {
        let mut final_text = String::new();
        let mut tool_calls: Vec<ToolCallRecord> = Vec::new();
        let mut thoughts: Vec<String> = Vec::new();
        let mut stream_err: Option<String> = None;
        while let Some(ev) = rx.recv().await {
            match ev {
                AcpStreamEvent::Delta(chunk) => {
                    final_text.push_str(&chunk);
                    if !chunk.is_empty() {
                        events.publish(ServerEvent::Team(TeamWsEvent::StreamDelta {
                            persona_id: persona_id.clone(),
                            trigger_id: stream_trigger_id.clone(),
                            delta: chunk,
                        }));
                    }
                }
                AcpStreamEvent::ToolCall(tc) => {
                    let merged = upsert_tool_call(&mut tool_calls, tc);
                    events.publish(ServerEvent::Team(TeamWsEvent::StreamToolCall {
                        persona_id: persona_id.clone(),
                        trigger_id: stream_trigger_id.clone(),
                        tool_call: merged.clone(),
                    }));
                    events.publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                        persona_id: persona_id.clone(),
                        running: true,
                        detail: Some(format_tool_call_detail(&persona_name, &merged)),
                    }));
                }
                AcpStreamEvent::Thought(thought) => {
                    if !thought.is_empty() {
                        thoughts.push(thought.clone());
                        events.publish(ServerEvent::Team(TeamWsEvent::StreamThought {
                            persona_id: persona_id.clone(),
                            trigger_id: stream_trigger_id.clone(),
                            thought,
                        }));
                    }
                }
                AcpStreamEvent::Error(e) => {
                    stream_err = Some(e);
                }
                AcpStreamEvent::Plan(_) | AcpStreamEvent::Usage(_) => {}
            }
        }
        (final_text, tool_calls, thoughts, stream_err)
    });

    let stream_res = state.acp_manager.stream_turn(req, tx, cancel_rx).await;
    let (final_text, tool_calls, thoughts, stream_err) = collect_task.await.unwrap_or_else(|_| {
        (
            String::new(),
            Vec::new(),
            Vec::new(),
            Some("ACP event collector panicked".to_string()),
        )
    });

    stream_res?;
    if let Some(err) = stream_err {
        return Err(err);
    }

    Ok(TurnOutcome {
        text: final_text,
        action_card: None,
        suppress_cardless_schedule: false,
        tool_calls,
        thoughts,
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_cursor_persona_turn(
    state: &AppState,
    runner: &TeamRunner,
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    cancel_rx: oneshot::Receiver<()>,
    model_override: Option<String>,
    route_hint: Option<&str>,
) -> Result<TurnOutcome, String> {
    let ws_path = runner.workspace_dir_for(&persona.id)?;
    let ws_str = ws_path.to_string_lossy().to_string();
    let chat_id = format!("team:{}", persona.id);

    let tok = state.session_tokens.mint(&chat_id, "cursor", &ws_str);
    let _token_guard = CursorTokenGuard {
        store: state.session_tokens.clone(),
        chat_id: chat_id.clone(),
    };

    let recent_messages = filter_messages_for_persona(
        team_db::list_messages(&state.db).unwrap_or_default(),
        &persona.id,
    );
    let envelope = build_prompt_envelope(persona, batch, &recent_messages, route_hint);
    let cursor_session_id = team_db::get_cursor_session_id(&state.db, &persona.id)
        .ok()
        .flatten();

    let raw_model = model_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            persona
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("grok");
    let model = if raw_model.starts_with("cursor:") {
        raw_model.to_string()
    } else {
        format!("cursor:{raw_model}")
    };

    let req = TurnRequest {
        swarm_id: String::new(),
        clankers_api_url: format!("http://127.0.0.1:{}", state.port),
        session_token: Some(tok.token),
        member_name: format!("persona-{}", persona.id),
        backend: BackendKind::Cursor,
        model,
        effort: None,
        workspace_path: ws_str,
        session_id: cursor_session_id,
        fork_session: false,
        prompt: envelope,
    };

    let events = state.events.clone();
    let pid = persona.id.clone();
    let pname = persona.name.clone();
    let on_activity = Arc::new(move |act: crate::swarm::types::MemberActivity| {
        events.publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
            persona_id: pid.clone(),
            running: true,
            detail: Some(format!("{pname}: {}", truncate_chars(&act.detail, 100))),
        }));
    });
    let on_quota = Arc::new(|_pool: String, _note: String| {});

    let res = cursor::run_cursor_turn(
        req,
        runner.cursor_procs(),
        cancel_rx,
        on_activity,
        on_quota,
    )
    .await;

    if let Some(ref sid) = res.session_id {
        let _ = team_db::set_cursor_session_id(&state.db, &persona.id, Some(sid));
    }

    if let Some(err) = res.error {
        return Err(err);
    }

    Ok(TurnOutcome {
        text: res.response_text,
        action_card: None,
        suppress_cardless_schedule: false,
        tool_calls: Vec::new(),
        thoughts: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_persona() -> TeamPersonaRecord {
        TeamPersonaRecord {
            id: "ops".into(),
            name: "Ops".into(),
            role: "SRE".into(),
            initials: "OP".into(),
            accent: "#5e6ad2".into(),
            status: "online".into(),
            system_prompt: String::new(),
            enabled: true,
            schedule_minutes: 0,
            sources: vec![],
            last_run_at: None,
            is_builtin: false,
            runtime: "acp".into(),
            agent_id: Some("mock".into()),
            model: None,
            workspace_dir: "/tmp/ws/ops".into(),
            avatar: Some("forge".into()),
            last_error: None,
            cron_expr: None,
            event_subscriptions: vec![],
            routing_mode: "auto".into(),
        }
    }

    #[test]
    fn test_reply_contract_suppression() {
        assert!(should_suppress_final_reply("NO_REPLY", false));
        assert!(should_suppress_final_reply("  NO_REPLY\n", false));
        assert!(should_suppress_final_reply("   ", false));
        assert!(should_suppress_final_reply("Hello team!", true));
        assert!(!should_suppress_final_reply("Hello team!", false));
        assert!(!should_suppress_final_reply("NO_REPLY is not alone", false));
    }

    #[test]
    fn test_prompt_envelope_formatting_and_truncation() {
        let persona = dummy_persona();
        let big_payload = serde_json::json!({ "blob": "x".repeat(12_000) });
        let trg = TeamTriggerRecord {
            id: "trg_123".into(),
            persona_id: "ops".into(),
            source: "webhook".into(),
            event: "Deploy failed".into(),
            payload: Some(big_payload),
            dedupe_key: None,
            status: "running".into(),
            error: None,
            message_id: None,
            created_at: "2026-12-15T00:00:00Z".into(),
            started_at: None,
            finished_at: None,
        };
        let env = build_prompt_envelope(&persona, &[trg], &[], None);
        assert!(env.contains("[clankers-team-trigger id=trg_123 persona=ops source=webhook at=2026-12-15T00:00:00Z]"));
        assert!(env.contains("event: Deploy failed"));
        assert!(env.contains("(truncated)"));
        assert!(env.contains("Read INSTRUCTIONS.md and MEMORY.md before acting. Reply NO_REPLY to stay silent."));
    }

    #[test]
    fn test_prompt_envelope_for_user_chat_encourages_direct_reply() {
        let persona = dummy_persona();
        let trg = TeamTriggerRecord {
            id: "trg_chat".into(),
            persona_id: "ops".into(),
            source: "user".into(),
            event: "Say hi to product manager".into(),
            payload: None,
            dedupe_key: None,
            status: "running".into(),
            error: None,
            message_id: None,
            created_at: "2026-12-17T22:51:00Z".into(),
            started_at: None,
            finished_at: None,
        };
        let env = build_prompt_envelope(&persona, &[trg], &[], None);
        assert!(env.contains("event: Say hi to product manager"));
        assert!(env.contains("The user is chatting with you directly"));
        assert!(env.contains("clankers grok-bot"));
        assert!(!env.contains("Reply NO_REPLY to stay silent"));
    }

    #[test]
    fn test_select_default_acp_agent_id_preference_order() {
        let mk = |id: &str, enabled: bool| AgentConfig {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            transport: "acp".into(),
            command: id.into(),
            args: vec![],
            env: Default::default(),
            default_model: String::new(),
            enabled,
            builtin: true,
        };
        assert_eq!(
            select_default_acp_agent_id(&[mk("mock", true), mk("claude", true), mk("agy", true)]),
            Some("agy".into())
        );
        assert_eq!(
            select_default_acp_agent_id(&[mk("mock", true), mk("agy", false), mk("claude", true)]),
            Some("claude".into())
        );
        assert_eq!(
            select_default_acp_agent_id(&[mk("mock", true), mk("codex", true)]),
            Some("codex".into())
        );
        assert_eq!(select_default_acp_agent_id(&[mk("mock", true)]), None);
    }

    #[test]
    fn test_filter_messages_for_persona_and_user_author_label() {
        let mk_msg = |id: &str, author_kind: &str, persona_id: Option<&str>, text: &str| {
            TeamMessageRecord {
                id: id.into(),
                author_kind: author_kind.into(),
                persona_id: persona_id.map(str::to_string),
                text: text.into(),
                created_at: "2026-12-17T00:00:00Z".into(),
                action_card: None,
                tool_calls: vec![],
                thoughts: vec![],
                route: None,
            }
        };

        let all = vec![
            mk_msg("m1", "user", None, "broadcast hello"),
            mk_msg("m2", "user", Some("ops"), "1:1 question for ops"),
            mk_msg("m3", "persona", Some("ops"), "ops answer"),
            mk_msg("m4", "user", Some("other"), "private to other bot"),
            mk_msg("m5", "persona", Some("other"), "other bot secret"),
        ];

        let filtered = filter_messages_for_persona(all, "ops");
        let ids: Vec<&str> = filtered.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec!["m1", "m2", "m3"]);

        let persona = dummy_persona();
        let trg = TeamTriggerRecord {
            id: "trg_1to1".into(),
            persona_id: "ops".into(),
            source: "user".into(),
            event: "Follow up".into(),
            payload: None,
            dedupe_key: None,
            status: "running".into(),
            error: None,
            message_id: None,
            created_at: "2026-12-17T00:01:00Z".into(),
            started_at: None,
            finished_at: None,
        };
        let env = build_prompt_envelope(&persona, &[trg], &filtered, None);
        assert!(env.contains("- user: broadcast hello"));
        assert!(env.contains("- user: 1:1 question for ops"));
        assert!(env.contains("- ops: ops answer"));
        assert!(!env.contains("private to other bot"));
        assert!(!env.contains("other bot secret"));
    }

    #[test]
    fn test_upsert_tool_call_merges_by_id() {
        let mut calls = Vec::new();
        let first = upsert_tool_call(
            &mut calls,
            ToolCallRecord {
                id: "call-1".into(),
                title: "Read INSTRUCTIONS.md".into(),
                kind: "read".into(),
                status: "running".into(),
                input: Some(serde_json::json!({ "path": "INSTRUCTIONS.md" })),
                output: None,
                diff: None,
            },
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(first.status, "running");

        let updated = upsert_tool_call(
            &mut calls,
            ToolCallRecord {
                id: "call-1".into(),
                title: "Tool call".into(), // placeholder should not overwrite original title
                kind: String::new(),
                status: "completed".into(),
                input: None,
                output: Some(serde_json::json!({ "ok": true })),
                diff: None,
            },
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(updated.title, "Read INSTRUCTIONS.md");
        assert_eq!(updated.kind, "read");
        assert_eq!(updated.status, "completed");
        assert!(updated.input.is_some());
        assert_eq!(updated.output, Some(serde_json::json!({ "ok": true })));
    }

    #[test]
    fn test_team_stream_ws_events_serialize_flat() {
        let delta_json: serde_json::Value = serde_json::from_str(
            &ServerEvent::Team(TeamWsEvent::StreamDelta {
                persona_id: "ops".into(),
                trigger_id: "trg_1".into(),
                delta: "Hello ".into(),
            })
            .to_ws_json()
            .unwrap(),
        )
        .unwrap();
        assert_eq!(delta_json["type"], "team_stream_delta");
        assert_eq!(delta_json["persona_id"], "ops");
        assert_eq!(delta_json["trigger_id"], "trg_1");
        assert_eq!(delta_json["delta"], "Hello ");
        assert!(delta_json.get("payload").is_none());

        let thought_json: serde_json::Value = serde_json::from_str(
            &ServerEvent::Team(TeamWsEvent::StreamThought {
                persona_id: "ops".into(),
                trigger_id: "trg_1".into(),
                thought: "Checking logs".into(),
            })
            .to_ws_json()
            .unwrap(),
        )
        .unwrap();
        assert_eq!(thought_json["type"], "team_stream_thought");
        assert_eq!(thought_json["thought"], "Checking logs");

        let tc_json: serde_json::Value = serde_json::from_str(
            &ServerEvent::Team(TeamWsEvent::StreamToolCall {
                persona_id: "ops".into(),
                trigger_id: "trg_1".into(),
                tool_call: ToolCallRecord {
                    id: "tc-9".into(),
                    title: "List issues".into(),
                    kind: "bash".into(),
                    status: "completed".into(),
                    input: None,
                    output: None,
                    diff: None,
                },
            })
            .to_ws_json()
            .unwrap(),
        )
        .unwrap();
        assert_eq!(tc_json["type"], "team_stream_tool_call");
        assert_eq!(tc_json["tool_call"]["id"], "tc-9");

        let route_json: serde_json::Value = serde_json::from_str(
            &ServerEvent::Team(TeamWsEvent::StreamRoute {
                persona_id: "ops".into(),
                trigger_id: "trg_1".into(),
                route: TeamTurnRoute {
                    intent: "deep_reasoning".into(),
                    agent_id: Some("claude".into()),
                    model: Some("opus".into()),
                    reason: "Architecture trade-off".into(),
                    source: "llm".into(),
                },
            })
            .to_ws_json()
            .unwrap(),
        )
        .unwrap();
        assert_eq!(route_json["type"], "team_stream_route");
        assert_eq!(route_json["persona_id"], "ops");
        assert_eq!(route_json["trigger_id"], "trg_1");
        assert_eq!(route_json["route"]["intent"], "deep_reasoning");
        assert_eq!(route_json["route"]["agent_id"], "claude");
        assert_eq!(route_json["route"]["model"], "opus");
        assert_eq!(route_json["route"]["reason"], "Architecture trade-off");
        assert_eq!(route_json["route"]["source"], "llm");
        assert!(route_json.get("payload").is_none());
    }

    #[tokio::test]
    async fn test_resolve_turn_route_prompt_hint_and_runner_detail() {
        let db = crate::db::Database::open_in_memory().unwrap();
        let agents = crate::agent_registry::AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 0);
        let runner = TeamRunner::new();
        let _ = runner.http_client();

        let mut persona = dummy_persona();
        persona.model = Some("neon".into());
        let trg = TeamTriggerRecord {
            id: "trg_route".into(),
            persona_id: "ops".into(),
            source: "user".into(),
            event: "Check Linear backlog".into(),
            payload: None,
            dedupe_key: None,
            status: "running".into(),
            error: None,
            message_id: None,
            created_at: "2026-12-18T00:00:00Z".into(),
            started_at: None,
            finished_at: None,
        };

        // Auto routing mode default route
        persona.routing_mode = "auto".into();
        let auto_route = resolve_turn_route(&state, &runner, &persona, &[trg.clone()]).await;
        assert_eq!(auto_route.intent, "tool_action");
        assert_eq!(auto_route.source, "heuristic");
        assert_eq!(auto_route.agent_id.as_deref(), Some("mock"));
        assert_eq!(auto_route.model.as_deref(), Some("neon"));

        // Pinned routing mode
        persona.routing_mode = "pinned".into();
        let pinned_route = resolve_turn_route(&state, &runner, &persona, &[trg.clone()]).await;
        assert_eq!(pinned_route.intent, "pinned");
        assert_eq!(pinned_route.source, "pinned");
        assert_eq!(pinned_route.agent_id.as_deref(), Some("mock"));
        assert_eq!(pinned_route.model.as_deref(), Some("neon"));

        // RunnerStatus detail includes agent_id/model when model is present
        assert_eq!(
            format_runner_working_detail(&persona, &auto_route, true),
            "Ops (mock/neon) is working..."
        );
        let model_less = TeamTurnRoute {
            intent: "tool_action".into(),
            agent_id: Some("agy".into()),
            model: None,
            reason: "Default".into(),
            source: "heuristic".into(),
        };
        assert_eq!(
            format_runner_working_detail(&persona, &model_less, true),
            "Ops (agy) is working..."
        );
        let mut llm_persona = persona.clone();
        llm_persona.runtime = "llm".into();
        assert_eq!(
            format_runner_working_detail(&llm_persona, &model_less, false),
            "Ops is thinking..."
        );

        // Prompt envelope appends optional route_hint
        let env = build_prompt_envelope(
            &persona,
            &[trg],
            &[],
            Some("Routing note (quick_chat): Keep reply brief."),
        );
        assert!(env.ends_with("Routing note (quick_chat): Keep reply brief."));
    }
}
