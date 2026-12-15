use crate::acp_manager::{AcpStreamEvent, AcpTurnRequest, SessionTokenStore};
use crate::models::{ChatMessage, ToolCallRecord};
use crate::routes::AppState;
use crate::swarm::backends::{cursor, TurnRequest};
use crate::swarm::types::BackendKind;
use crate::team::db as team_db;
use crate::team::models::{
    NewActionCard, TeamMessageRecord, TeamPersonaRecord, TeamTriggerRecord, TeamWsEvent,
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

/// Builds the single user-message prompt envelope for an `acp` or `cursor` persona turn.
/// Supports both a single trigger and a coalesced batch of queued triggers.
pub fn build_prompt_envelope(
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    recent_messages: &[TeamMessageRecord],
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
            let author = m.persona_id.as_deref().unwrap_or(&m.author_kind);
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

    out.push_str("Read INSTRUCTIONS.md and MEMORY.md before acting. Reply NO_REPLY to stay silent.");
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

    let initial_detail = match persona.runtime.as_str() {
        "acp" => format!("{} ({}) is working...", persona.name, persona.agent_id.as_deref().unwrap_or("acp")),
        "cursor" => format!("{} (cursor) is working...", persona.name),
        _ => format!("{} is thinking...", persona.name),
    };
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
        "acp" => run_acp_turn(&state, &runner, &persona, &batch, inner_cancel_rx).await,
        "cursor" => run_cursor_persona_turn(&state, &runner, &persona, &batch, inner_cancel_rx).await,
        _ => run_llm_turn(&state, &runner, &persona, &batch, inner_cancel_rx).await,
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
                    if let Ok(msg) = team_db::create_message(
                        &state.db,
                        "persona",
                        Some(&persona_id),
                        outcome.text.trim(),
                        card,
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
    })
}

async fn run_acp_turn(
    state: &AppState,
    runner: &TeamRunner,
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    cancel_rx: oneshot::Receiver<()>,
) -> Result<TurnOutcome, String> {
    let agent_id = persona
        .agent_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "ACP persona requires a configured agent_id".to_string())?
        .to_string();

    let ws_path = runner.workspace_dir_for(&persona.id)?;
    let recent_messages = team_db::list_messages(&state.db).unwrap_or_default();
    let envelope = build_prompt_envelope(persona, batch, &recent_messages);
    let primary_trigger_id = batch
        .first()
        .map(|t| t.id.clone())
        .unwrap_or_else(|| format!("trg_{}", uuid::Uuid::new_v4()));

    let chat_id = format!("team:{}", persona.id);
    let envelope_msg = ChatMessage {
        id: primary_trigger_id,
        chat_id: chat_id.clone(),
        role: "user".to_string(),
        content: envelope,
        model: persona.model.clone(),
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
        model: persona.model.clone(),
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
        let mut stream_err: Option<String> = None;
        while let Some(ev) = rx.recv().await {
            match ev {
                AcpStreamEvent::Delta(chunk) => final_text.push_str(&chunk),
                AcpStreamEvent::ToolCall(tc) => {
                    events.publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                        persona_id: persona_id.clone(),
                        running: true,
                        detail: Some(format_tool_call_detail(&persona_name, &tc)),
                    }));
                }
                AcpStreamEvent::Error(e) => {
                    stream_err = Some(e);
                }
                AcpStreamEvent::Thought(_)
                | AcpStreamEvent::Plan(_)
                | AcpStreamEvent::Usage(_) => {}
            }
        }
        (final_text, stream_err)
    });

    let stream_res = state.acp_manager.stream_turn(req, tx, cancel_rx).await;
    let (final_text, stream_err) = collect_task
        .await
        .unwrap_or_else(|_| (String::new(), Some("ACP event collector panicked".to_string())));

    stream_res?;
    if let Some(err) = stream_err {
        return Err(err);
    }

    Ok(TurnOutcome {
        text: final_text,
        action_card: None,
        suppress_cardless_schedule: false,
    })
}

async fn run_cursor_persona_turn(
    state: &AppState,
    runner: &TeamRunner,
    persona: &TeamPersonaRecord,
    batch: &[TeamTriggerRecord],
    cancel_rx: oneshot::Receiver<()>,
) -> Result<TurnOutcome, String> {
    let ws_path = runner.workspace_dir_for(&persona.id)?;
    let ws_str = ws_path.to_string_lossy().to_string();
    let chat_id = format!("team:{}", persona.id);

    let tok = state.session_tokens.mint(&chat_id, "cursor", &ws_str);
    let _token_guard = CursorTokenGuard {
        store: state.session_tokens.clone(),
        chat_id: chat_id.clone(),
    };

    let recent_messages = team_db::list_messages(&state.db).unwrap_or_default();
    let envelope = build_prompt_envelope(persona, batch, &recent_messages);
    let cursor_session_id = team_db::get_cursor_session_id(&state.db, &persona.id)
        .ok()
        .flatten();

    let raw_model = persona
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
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
        let env = build_prompt_envelope(&persona, &[trg], &[]);
        assert!(env.contains("[clankers-team-trigger id=trg_123 persona=ops source=webhook at=2026-12-15T00:00:00Z]"));
        assert!(env.contains("event: Deploy failed"));
        assert!(env.contains("(truncated)"));
        assert!(env.contains("Read INSTRUCTIONS.md and MEMORY.md before acting. Reply NO_REPLY to stay silent."));
    }
}
