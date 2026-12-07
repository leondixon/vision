use crate::artifacts;
use crate::db::Database;
use crate::integrations;
use crate::llm;
use crate::models::*;
use crate::orchestrator;
use crate::routes::{
    build_bot_workspace_context, build_thread_bot_context, build_thread_volatile_context,
    working_bot_from_bot,
};
use axum::http::StatusCode;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, watch, RwLock};
use tokio::task::JoinSet;
use uuid::Uuid;

pub const MAX_RESUME_ATTEMPTS: i64 = 5;
const MAX_HANDOFF_HOPS: u8 = 6;
const MAX_PARALLEL_AGENTS: usize = 4;
const PARTIAL_SAVE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedHandoffTask {
    pub from_bot_id: String,
    pub source_message_id: String,
    pub to_bot_id: String,
    pub task_summary: String,
    pub hop: u8,
    #[serde(default)]
    pub pickup_message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadRunState {
    pub thread_id: String,
    pub user_msg_id: String,
    pub is_main_thread: bool,
    pub pending_responders: VecDeque<String>,
    #[serde(default)]
    pub active_responder_bot_id: Option<String>,
    #[serde(default)]
    pub active_responder_bot_ids: Vec<String>,
    #[serde(default)]
    pub handoff_queue: VecDeque<PersistedHandoffTask>,
    #[serde(default)]
    pub active_handoff: Option<PersistedHandoffTask>,
    #[serde(default)]
    pub active_handoffs: Vec<PersistedHandoffTask>,
    #[serde(default)]
    pub reply_counts: HashMap<String, u8>,
    #[serde(default)]
    pub queued_bot_ids: HashSet<String>,
    #[serde(default)]
    pub turn_transcript: Vec<ThreadMessage>,
    #[serde(default)]
    pub resume_note: Option<String>,
    #[serde(default)]
    pub run_started_at: String,
}

#[derive(Debug, Clone)]
struct SubchatOutcomeCandidate {
    responder: Bot,
    raw_full_text: String,
    final_content: String,
    explicit_outcome: Option<String>,
    all_art_ids: Vec<String>,
    is_blocked: bool,
}

fn select_promotable_subchat_outcome<'a>(
    user_text: &str,
    candidates: &'a [SubchatOutcomeCandidate],
) -> Option<&'a SubchatOutcomeCandidate> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            orchestrator::should_promote_subchat_outcome(
                user_text,
                &c.raw_full_text,
                &c.final_content,
                c.explicit_outcome.as_deref(),
                false,
                !c.all_art_ids.is_empty(),
                c.is_blocked,
            )
        })
        .max_by_key(|(idx, c)| {
            let has_explicit = c
                .explicit_outcome
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()) as u8;
            let has_exec = (orchestrator::raw_output_used_implementation_tools(&c.raw_full_text)
                || !c.all_art_ids.is_empty()) as u8;
            let is_chief = (c.responder.role == "chief_of_staff") as u8;
            (has_explicit, has_exec, is_chief, *idx)
        })
        .map(|(_, c)| c)
}

fn format_outcome_card_body(raw_content: &str, responder_name: &str) -> (String, String) {
    let clean_no_decisions = orchestrator::strip_decision_sections(raw_content);
    let clean_prose = orchestrator::strip_code_fences(&clean_no_decisions);
    let sig = orchestrator::extract_status_summary(&clean_prose, responder_name);
    let body = if !clean_prose.trim().is_empty() {
        clean_prose
    } else if !sig.summary.trim().is_empty() {
        sig.summary.clone()
    } else if !clean_no_decisions.trim().is_empty() {
        clean_no_decisions
    } else {
        raw_content.to_string()
    };
    (body, sig.summary)
}

fn trigger_background_guide_sync(db: Database, thread_id: String) {
    if let Ok(rt) = tokio::runtime::Handle::try_current() {
        rt.spawn_blocking(move || {
            let _ = crate::pr_guide::build_pr_guide(
                &db,
                "thread",
                Some(&thread_id),
                None,
                Some("auto"),
            );
        });
    }
}

pub struct DecisionResolutionEffects {
    pub main_message: Option<ThreadMessage>,
    pub parent_thread: Option<Thread>,
    pub ready_for_spec: bool,
    pub ready_to_resume: bool,
}

/// Applies side effects when a decision transitions from open -> resolved:
/// posts a single concise `decision_resolved` outcome card to the parent main thread,
/// applies any `refines_layer` workflow promotion, reloads parent thread, and triggers Guide sync.
pub fn apply_decision_resolved_side_effects(
    db: &Database,
    updated: &ThreadDecision,
    post_to_main: bool,
) -> DecisionResolutionEffects {
    let mut main_message: Option<ThreadMessage> = None;
    if post_to_main {
        let settings = db.get_settings().unwrap_or_default();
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
        if let Ok(msg) = db.insert_thread_message(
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

    if let Some(ref target_layer) = updated.refines_layer {
        if let Ok(Some(parent)) = db.get_thread(&updated.thread_id) {
            if let Some(mut wf) = parent.workflow.clone() {
                let now = Utc::now().to_rfc3339();
                let res_trimmed = updated.resolution.trim();
                let note = if !res_trimmed.is_empty()
                    && !res_trimmed.eq_ignore_ascii_case("approved")
                    && !res_trimmed.eq_ignore_ascii_case("resolved")
                {
                    res_trimmed.to_string()
                } else if let Some(ref prop) = updated.proposed_change {
                    if !prop.trim().is_empty() {
                        prop.trim().to_string()
                    } else {
                        updated.title.clone()
                    }
                } else {
                    updated.title.clone()
                };
                let section = updated
                    .refines_section
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| updated.title.clone());

                match target_layer.as_str() {
                    "goal" => {
                        let prev_auto_title = wf.auto_thread_title.clone();
                        wf.goal_version = wf.goal_version.max(1) + 1;
                        wf.last_refined_note = Some(if note == updated.title {
                            note
                        } else {
                            format!("{}: {}", updated.title, note)
                        });
                        wf.last_refined_section = Some(section);
                        wf.last_refined_at = Some(now.clone());
                        wf.updated_at = now;
                        let prev_goal = wf.goal.clone();
                        let _ = db.sync_thread_title_from_goal(
                            &parent,
                            &mut wf,
                            Some(prev_goal.as_str()),
                            prev_auto_title.as_deref(),
                            None,
                        );
                    }
                    "product" => {
                        wf.product_promoted_at = Some(now.clone());
                        wf.last_refined_section = Some(section);
                        wf.updated_at = now;
                    }
                    "technical" => {
                        wf.technical_promoted_at = Some(now.clone());
                        wf.last_refined_section = Some(section);
                        wf.updated_at = now;
                    }
                    _ => {}
                }
                let _ = db.update_thread_workflow(&updated.thread_id, Some(&wf));
            }
        }
    }

    let parent_thread = db.get_thread(&updated.thread_id).ok().flatten();
    let ready_for_spec = parent_thread.as_ref().is_some_and(|t| {
        t.workflow.as_ref().is_some_and(|w| w.stage == "grilling")
            && t.open_decision_count == 0
            && t.decision_count > 0
    });
    let ready_to_resume = parent_thread.as_ref().is_some_and(|t| {
        t.workflow
            .as_ref()
            .is_some_and(|w| w.stage == "implementing")
            && t.open_decision_count == 0
    });
    trigger_background_guide_sync(db.clone(), updated.thread_id.clone());

    DecisionResolutionEffects {
        main_message,
        parent_thread,
        ready_for_spec,
        ready_to_resume,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotRunState {
    pub bot_id: String,
    pub user_msg_id: String,
    pub is_chief: bool,
    #[serde(default)]
    pub resume_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunCheckpointState {
    Thread(ThreadRunState),
    Bot(BotRunState),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopSignal {
    Running,
    UserCancelled,
    ServerShutdown,
}

#[derive(Debug, Clone)]
pub enum RunEvent {
    Bot(StreamEvent),
    Thread(ThreadStreamEvent),
}

#[derive(Debug, Clone)]
pub struct LiveRunSnapshot {
    pub working_bots: Vec<WorkingBot>,
    pub thinking_bot: Option<ThreadThinkingBotSnapshot>,
    pub streaming_text: String,
    pub active_bot_id: Option<String>,
    pub active_bot_name: Option<String>,
    pub active_activity: Option<String>,
    pub attempt_count: i64,
    pub updated_at: String,
}

pub struct ActiveRunHandle {
    pub run_id: String,
    pub scope_type: String,
    pub scope_id: String,
    pub trigger_message_id: Option<String>,
    pub created_at: String,
    pub tx: broadcast::Sender<RunEvent>,
    pub stop_tx: watch::Sender<StopSignal>,
    pub snapshot: Arc<RwLock<LiveRunSnapshot>>,
}

impl ActiveRunHandle {
    async fn to_summary(&self) -> ActiveRunSummary {
        let snap = self.snapshot.read().await;
        ActiveRunSummary {
            id: self.run_id.clone(),
            scope_type: self.scope_type.clone(),
            scope_id: self.scope_id.clone(),
            status: "running".to_string(),
            trigger_message_id: self.trigger_message_id.clone(),
            active_bot_id: snap.active_bot_id.clone(),
            active_bot_name: snap.active_bot_name.clone(),
            active_activity: snap.active_activity.clone(),
            working_bots: snap.working_bots.clone(),
            thinking_bot: snap.thinking_bot.clone(),
            streaming_text: snap.streaming_text.clone(),
            attempt_count: snap.attempt_count,
            created_at: self.created_at.clone(),
            updated_at: snap.updated_at.clone(),
        }
    }
}

#[derive(Clone)]
pub struct RunManager {
    pub db: Database,
    active: Arc<RwLock<HashMap<(String, String), Arc<ActiveRunHandle>>>>,
}

fn char_tail(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        s.chars().skip(count - max_chars).collect()
    }
}

pub fn format_resume_note(attempt: i64, partial_output: &str) -> String {
    let mut note = format!(
        "RESUMED AFTER APP RESTART (attempt {attempt}): Clankers restarted while you were working. Inspect the current workspace/git state to avoid repeating already-completed edits, and continue cleanly from where you left off."
    );
    let trimmed = partial_output.trim();
    if !trimmed.is_empty() {
        note.push_str("\n\nPartial output recorded before restart:\n");
        note.push_str(&char_tail(trimmed, 1500));
    }
    note
}

pub fn append_resume_note(base: Option<String>, note: Option<&str>) -> Option<String> {
    let Some(n) = note.map(str::trim).filter(|s| !s.is_empty()) else {
        return base;
    };
    match base {
        Some(existing) if !existing.trim().is_empty() => {
            Some(format!("{}\n\n{}", existing.trim(), n))
        }
        _ => Some(n.to_string()),
    }
}

pub fn prepare_resumed_run_state(
    record: &AgentRunRecord,
    new_attempt: i64,
) -> Result<RunCheckpointState, String> {
    let parsed: RunCheckpointState = serde_json::from_str(&record.state_json)
        .map_err(|e| format!("parse run checkpoint state_json: {e}"))?;
    let note = format_resume_note(new_attempt, &record.partial_output);

    match parsed {
        RunCheckpointState::Thread(mut st) => {
            let mut resumed_handoffs = std::mem::take(&mut st.active_handoffs);
            if let Some(legacy_handoff) = st.active_handoff.take() {
                if !resumed_handoffs.iter().any(|h| {
                    h.to_bot_id == legacy_handoff.to_bot_id
                        && h.source_message_id == legacy_handoff.source_message_id
                        && h.hop == legacy_handoff.hop
                        && h.pickup_message_id == legacy_handoff.pickup_message_id
                }) {
                    resumed_handoffs.push(legacy_handoff);
                }
            }
            for h in resumed_handoffs.into_iter().rev() {
                let already_present = h.pickup_message_id.is_some()
                    && st
                        .handoff_queue
                        .iter()
                        .any(|q| q.pickup_message_id == h.pickup_message_id);
                if !already_present {
                    st.queued_bot_ids.insert(h.to_bot_id.clone());
                    st.handoff_queue.push_front(h);
                }
            }

            let mut resumed_responders = std::mem::take(&mut st.active_responder_bot_ids);
            if let Some(legacy_id) = st.active_responder_bot_id.take() {
                if !resumed_responders.contains(&legacy_id) {
                    resumed_responders.push(legacy_id);
                }
            }
            if !resumed_responders.is_empty() {
                let mut combined = VecDeque::new();
                let mut seen = HashSet::new();
                for id in resumed_responders
                    .into_iter()
                    .chain(st.pending_responders.drain(..))
                {
                    if seen.insert(id.clone()) {
                        combined.push_back(id);
                    }
                }
                st.pending_responders = combined;
            }

            st.resume_note = Some(note);
            Ok(RunCheckpointState::Thread(st))
        }
        RunCheckpointState::Bot(mut st) => {
            st.resume_note = Some(note);
            Ok(RunCheckpointState::Bot(st))
        }
    }
}

fn thinking_snapshot_from_bot(bot: &Bot) -> ThreadThinkingBotSnapshot {
    ThreadThinkingBotSnapshot {
        bot_id: bot.id.clone(),
        bot_name: bot.name.clone(),
        bot_shape: bot.shape.clone(),
        bot_color: bot.color.clone(),
        bot_provider: bot.provider.clone(),
    }
}

fn mark_pickup_card_status(db: &Database, pickup_msg_id: &str, status: &str) -> Option<ThreadMessage> {
    let existing = db.get_thread_message(pickup_msg_id).ok().flatten()?;
    let mut meta = existing.metadata.unwrap_or_else(|| json!({}));
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("kind".to_string(), json!("handoff_pickup"));
        obj.insert("status".to_string(), json!(status));
    }
    db.update_thread_message_metadata(pickup_msg_id, meta)
        .ok()
        .flatten()
}

fn is_internal_agent_chatter_msg(msg: &ThreadMessage) -> bool {
    msg.metadata
        .as_ref()
        .and_then(|m| m.get("kind"))
        .and_then(|k| k.as_str())
        == Some("agent_chatter")
}

pub fn workflow_blocks_handoffs(thread: &Thread) -> bool {
    matches!(
        thread.workflow.as_ref().map(|w| w.stage.as_str()),
        Some("grilling" | "spec_review")
    )
}

fn resolve_recommended_team_and_bots(
    db: &Database,
    all_bots: &[Bot],
    team_hint: Option<&str>,
    agent_hints: &[String],
) -> (Option<String>, Option<String>, Vec<String>, Vec<String>) {
    let mut rec_team_id: Option<String> = None;
    let mut rec_team_name: Option<String> = None;
    let mut bot_ids: Vec<String> = Vec::new();
    let mut bot_names: Vec<String> = Vec::new();

    if let Some(hint) = team_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(teams) = db.list_teams() {
            let found = teams
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(hint) || t.id == hint)
                .or_else(|| {
                    let hl = hint.to_lowercase();
                    teams.iter().find(|t| t.name.to_lowercase().contains(&hl))
                });
            if let Some(team) = found {
                rec_team_id = Some(team.id.clone());
                rec_team_name = Some(team.name.clone());
                for m in &team.members {
                    if let Some(b) = all_bots.iter().find(|b| b.id == m.bot_id) {
                        if !bot_ids.contains(&b.id) {
                            bot_ids.push(b.id.clone());
                            bot_names.push(b.name.clone());
                        }
                    }
                }
            }
        }
    }

    for hint in agent_hints {
        let trimmed = hint.trim().trim_start_matches('@');
        if trimmed.is_empty() {
            continue;
        }
        if let Some(b) = all_bots
            .iter()
            .find(|b| b.name.eq_ignore_ascii_case(trimmed) || b.id == trimmed)
        {
            if !bot_ids.contains(&b.id) {
                bot_ids.push(b.id.clone());
                bot_names.push(b.name.clone());
            }
        }
    }

    (rec_team_id, rec_team_name, bot_ids, bot_names)
}

fn resolve_chatter_recipient(
    from_bot_id: &str,
    reply_mentions: &[String],
    all_bots: &[Bot],
) -> Option<String> {
    reply_mentions
        .iter()
        .find(|mid| {
            mid.as_str() != from_bot_id
                && all_bots
                    .iter()
                    .any(|b| b.id == **mid && b.role != "chief_of_staff")
        })
        .cloned()
}

fn persist_agent_chatter(
    db: &Database,
    thread: &mut Thread,
    handle: &ActiveRunHandle,
    responder: &Bot,
    to_bot_id: Option<&str>,
    handoff_label: Option<&str>,
    content: &str,
    reply_to_id: Option<String>,
    reply_mentions: &[String],
) {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return;
    }
    let meta = json!({
        "kind": "agent_chatter",
        "from_bot_id": responder.id,
        "to_bot_id": to_bot_id,
        "handoff_label": handoff_label,
    });
    if let Ok(chatter_msg) = db.insert_thread_message(
        &thread.id,
        "bot",
        Some(responder.id.clone()),
        &responder.name,
        Some(responder.shape.clone()),
        Some(responder.color.clone()),
        responder.provider.clone(),
        trimmed,
        reply_to_id,
        reply_mentions.to_vec(),
        vec![],
        Some(meta),
        false,
    ) {
        *thread = db.get_thread(&thread.id).ok().flatten().unwrap_or_else(|| thread.clone());
        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
            message: chatter_msg,
            thread: thread.clone(),
        }));
    }
}

fn max_replies_for_handoff(from_bot: &Bot, to_bot: &Bot) -> u8 {
    if llm::is_tech_lead_bot(to_bot) {
        3
    } else if llm::is_builder_bot(to_bot) {
        2
    } else if to_bot.role == "chief_of_staff" {
        2
    } else if llm::is_tech_lead_bot(from_bot) || llm::is_builder_bot(from_bot) {
        2
    } else {
        1
    }
}

fn enqueue_handoffs(
    from_bot: &Bot,
    source_message_id: &str,
    final_content: &str,
    reply_mentions: &[String],
    current_hop: u8,
    current_thread: &Thread,
    all_bots: &[Bot],
    state: &mut ThreadRunState,
) {
    if current_hop >= MAX_HANDOFF_HOPS {
        return;
    }
    let mentions_both_lead_and_builder = !llm::is_tech_lead_bot(from_bot)
        && reply_mentions.iter().any(|mid| {
            mid != &from_bot.id
                && current_thread.participants.iter().any(|p| p.bot_id == *mid)
                && all_bots
                    .iter()
                    .any(|b| b.id == *mid && llm::is_tech_lead_bot(b))
        })
        && reply_mentions.iter().any(|mid| {
            mid != &from_bot.id
                && current_thread.participants.iter().any(|p| p.bot_id == *mid)
                && all_bots
                    .iter()
                    .any(|b| b.id == *mid && llm::is_builder_bot(b))
        });

    let mentions_both_lead_and_chief = !llm::is_tech_lead_bot(from_bot)
        && reply_mentions.iter().any(|mid| {
            mid != &from_bot.id
                && current_thread.participants.iter().any(|p| p.bot_id == *mid)
                && all_bots
                    .iter()
                    .any(|b| b.id == *mid && llm::is_tech_lead_bot(b))
        })
        && reply_mentions.iter().any(|mid| {
            mid != &from_bot.id
                && current_thread.participants.iter().any(|p| p.bot_id == *mid)
                && all_bots
                    .iter()
                    .any(|b| b.id == *mid && b.role == "chief_of_staff")
        });

    for mid in reply_mentions {
        if mid == &from_bot.id {
            continue;
        }
        let is_participant = current_thread.participants.iter().any(|p| p.bot_id == *mid);
        if !is_participant {
            continue;
        }
        let Some(to_bot) = all_bots.iter().find(|b| b.id == *mid) else {
            continue;
        };
        if mentions_both_lead_and_builder && llm::is_builder_bot(to_bot) {
            continue;
        }
        if mentions_both_lead_and_chief && to_bot.role == "chief_of_staff" {
            continue;
        }
        let max_replies = max_replies_for_handoff(from_bot, to_bot);
        if state.reply_counts.get(mid).copied().unwrap_or(0) >= max_replies
            || state.queued_bot_ids.contains(mid)
        {
            continue;
        }
        let task_summary = orchestrator::extract_handoff_summary(final_content, &to_bot.name);
        state.queued_bot_ids.insert(mid.clone());
        state.handoff_queue.push_back(PersistedHandoffTask {
            from_bot_id: from_bot.id.clone(),
            source_message_id: source_message_id.to_string(),
            to_bot_id: mid.clone(),
            task_summary,
            hop: current_hop + 1,
            pickup_message_id: None,
        });
    }
}

pub struct SelectedHandoffItem {
    pub task: PersistedHandoffTask,
    pub responder: Bot,
    pub from_bot: Bot,
}

fn pop_responder_wave(
    state: &mut ThreadRunState,
    all_bots: &[Bot],
    max_wave: usize,
) -> Vec<Bot> {
    let mut wave = Vec::new();
    let mut seen = HashSet::new();
    while wave.len() < max_wave {
        let Some(responder_id) = state.pending_responders.pop_front() else {
            break;
        };
        let Some(bot) = all_bots.iter().find(|b| b.id == responder_id) else {
            continue;
        };
        if seen.insert(bot.id.clone()) {
            wave.push(bot.clone());
        }
    }
    wave
}

pub fn select_parallel_handoff_wave(
    state: &mut ThreadRunState,
    all_bots: &[Bot],
    max_wave: usize,
) -> Vec<SelectedHandoffItem> {
    let mut candidates: Vec<PersistedHandoffTask> = std::mem::take(&mut state.active_handoffs);
    if let Some(legacy) = state.active_handoff.take() {
        if !candidates.iter().any(|h| {
            h.to_bot_id == legacy.to_bot_id
                && h.source_message_id == legacy.source_message_id
                && h.hop == legacy.hop
                && h.pickup_message_id == legacy.pickup_message_id
        }) {
            candidates.push(legacy);
        }
    }
    candidates.extend(state.handoff_queue.drain(..));

    let mut wave = Vec::new();
    let mut selected_bot_ids = HashSet::new();
    let mut deferred = VecDeque::new();

    for task in candidates {
        let Some(responder) = all_bots.iter().find(|b| b.id == task.to_bot_id).cloned() else {
            continue;
        };
        let Some(from_bot) = all_bots.iter().find(|b| b.id == task.from_bot_id).cloned() else {
            continue;
        };
        let max_replies = max_replies_for_handoff(&from_bot, &responder);
        if task.pickup_message_id.is_none()
            && state.reply_counts.get(&task.to_bot_id).copied().unwrap_or(0) >= max_replies
        {
            continue;
        }

        if wave.len() >= max_wave || selected_bot_ids.contains(&task.to_bot_id) {
            deferred.push_back(task);
        } else {
            selected_bot_ids.insert(task.to_bot_id.clone());
            wave.push(SelectedHandoffItem {
                task,
                responder,
                from_bot,
            });
        }
    }

    state.handoff_queue = deferred;
    state.queued_bot_ids = state
        .handoff_queue
        .iter()
        .map(|t| t.to_bot_id.clone())
        .collect();
    wave
}

enum StreamStopReason {
    Completed,
    ServerShutdown,
    UserCancelled,
}

struct CollectedThreadStream {
    full_text: String,
    tool_art_ids: Vec<String>,
    had_error: bool,
    stop_reason: StreamStopReason,
}

struct PreparedHandoffItem {
    task: PersistedHandoffTask,
    responder: Bot,
    pickup_msg: Option<ThreadMessage>,
}

struct ParallelHandoffOutput {
    item: PreparedHandoffItem,
    full_text: String,
    clean_prose: String,
    task_updates: Option<orchestrator::TaskUpdatePayload>,
    artifact_blocks: Vec<artifacts::ParsedArtifactBlock>,
    tool_art_ids: Vec<String>,
    had_error: bool,
    stop_reason: StreamStopReason,
}

struct HandoffOutcomeInfo {
    responder: Bot,
    raw_full_text: String,
    final_content: String,
    explicit_outcome: Option<String>,
    explicit_decision_resolution: Option<String>,
    all_art_ids: Vec<String>,
    is_blocked: bool,
}

#[allow(clippy::too_many_arguments)]
async fn stream_thread_reply_collect(
    db: &Database,
    handle: &Arc<ActiveRunHandle>,
    responder: &Bot,
    thread: &Thread,
    history: Vec<ThreadMessage>,
    settings: &AppSettings,
    resume_note: Option<&str>,
    root_thread_id: &str,
    stop_rx: &mut watch::Receiver<StopSignal>,
    stream_deltas: bool,
) -> CollectedThreadStream {
    match *stop_rx.borrow() {
        StopSignal::ServerShutdown => {
            return CollectedThreadStream {
                full_text: String::new(),
                tool_art_ids: Vec::new(),
                had_error: false,
                stop_reason: StreamStopReason::ServerShutdown,
            };
        }
        StopSignal::UserCancelled => {
            return CollectedThreadStream {
                full_text: String::new(),
                tool_art_ids: Vec::new(),
                had_error: false,
                stop_reason: StreamStopReason::UserCancelled,
            };
        }
        StopSignal::Running => {}
    }
    let skills = db.list_skills(&responder.id).unwrap_or_default();
    let ws_ctx = append_resume_note(
        build_thread_bot_context(db, responder, thread),
        resume_note,
    );
    let volatile_ctx = build_thread_volatile_context(db, thread);
    let _ = root_thread_id;
    let mut llm_rx = llm::stream_thread_reply(
        responder.clone(),
        thread.clone(),
        history,
        skills,
        settings.clone(),
        ws_ctx,
        volatile_ctx,
        Some(db.clone()),
        None,
    );

    let mut full_text = String::new();
    let mut art_filter = artifacts::ArtifactBlockStreamFilter::new();
    let mut had_error = false;
    let mut last_partial_save = Instant::now();
    let mut stop_reason = StreamStopReason::Completed;

    loop {
        tokio::select! {
            biased;
            changed = stop_rx.changed() => {
                if changed.is_ok() {
                    match *stop_rx.borrow() {
                        StopSignal::ServerShutdown => {
                            stop_reason = StreamStopReason::ServerShutdown;
                            break;
                        }
                        StopSignal::UserCancelled => {
                            stop_reason = StreamStopReason::UserCancelled;
                            break;
                        }
                        StopSignal::Running => {}
                    }
                }
            }
            chunk = llm_rx.recv() => {
                let Some(chunk) = chunk else { break; };
                match chunk {
                    Ok(delta) => {
                        full_text.push_str(&delta);
                        if last_partial_save.elapsed() >= PARTIAL_SAVE_INTERVAL {
                            let _ = db.update_agent_run_partial_output(&handle.run_id, &full_text);
                            last_partial_save = Instant::now();
                        }
                        if stream_deltas {
                            let visible = orchestrator::strip_acp_activity_markers(
                                &art_filter.push(&delta),
                            );
                            if !visible.is_empty() {
                                {
                                    let mut snap = handle.snapshot.write().await;
                                    snap.streaming_text.push_str(&visible);
                                    snap.updated_at = Utc::now().to_rfc3339();
                                }
                                let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDelta {
                                    bot_id: responder.id.clone(),
                                    text: visible,
                                }));
                            }
                        }
                    }
                    Err(err) => {
                        had_error = true;
                        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::Error {
                            bot_id: Some(responder.id.clone()),
                            error: err,
                        }));
                        break;
                    }
                }
            }
        }
    }

    if !matches!(stop_reason, StreamStopReason::Completed) {
        drop(llm_rx);
        return CollectedThreadStream {
            full_text,
            tool_art_ids: Vec::new(),
            had_error,
            stop_reason,
        };
    }

    if stream_deltas && !had_error {
        let tail = orchestrator::strip_acp_activity_markers(&art_filter.finish());
        if !tail.is_empty() {
            let mut snap = handle.snapshot.write().await;
            snap.streaming_text.push_str(&tail);
            let _ = handle
                .tx
                .send(RunEvent::Thread(ThreadStreamEvent::BotDelta {
                    bot_id: responder.id.clone(),
                    text: tail,
                }));
        }
    }

    CollectedThreadStream {
        full_text,
        tool_art_ids: Vec::new(),
        had_error,
        stop_reason,
    }
}

fn collect_pickup_ids(state: &ThreadRunState) -> Vec<String> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for h in state
        .active_handoffs
        .iter()
        .chain(state.active_handoff.iter())
        .chain(state.handoff_queue.iter())
    {
        if let Some(ref pid) = h.pickup_message_id {
            if seen.insert(pid.clone()) {
                ids.push(pid.clone());
            }
        }
    }
    ids
}

fn is_at_or_after_run_start(
    msg_created_at: &str,
    run_started_at: &str,
    run_started_dt: Option<chrono::DateTime<chrono::FixedOffset>>,
) -> bool {
    if run_started_at.is_empty() {
        return true;
    }
    if let Some(run_dt) = run_started_dt {
        if let Ok(msg_dt) = chrono::DateTime::parse_from_rfc3339(msg_created_at) {
            return msg_dt >= run_dt;
        }
    }
    msg_created_at >= run_started_at
}

impl RunManager {
    pub fn new(db: Database) -> Self {
        Self {
            db,
            active: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn list_active_summaries(&self) -> Vec<ActiveRunSummary> {
        let handles: Vec<Arc<ActiveRunHandle>> = {
            let guard = self.active.read().await;
            guard.values().cloned().collect()
        };
        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            out.push(h.to_summary().await);
        }
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        out
    }

    pub async fn subscribe_scope(
        &self,
        scope_type: &str,
        scope_id: &str,
    ) -> Option<(ActiveRunSummary, broadcast::Receiver<RunEvent>)> {
        let handle = {
            let guard = self.active.read().await;
            guard
                .get(&(scope_type.to_string(), scope_id.to_string()))
                .cloned()
        }?;
        let rx = handle.tx.subscribe();
        let summary = handle.to_summary().await;
        Some((summary, rx))
    }

    pub async fn cancel_scope(&self, scope_type: &str, scope_id: &str) -> bool {
        let handle = {
            let guard = self.active.read().await;
            guard
                .get(&(scope_type.to_string(), scope_id.to_string()))
                .cloned()
        };
        if let Some(h) = handle {
            h.stop_tx.send_replace(StopSignal::UserCancelled);
            let _ = self.db.cancel_running_runs_for_scope(scope_type, scope_id);
            true
        } else {
            self.db
                .cancel_running_runs_for_scope(scope_type, scope_id)
                .map(|n| n > 0)
                .unwrap_or(false)
        }
    }

    pub async fn shutdown_for_restart(&self) {
        let handles: Vec<Arc<ActiveRunHandle>> = {
            let guard = self.active.read().await;
            guard.values().cloned().collect()
        };
        for h in &handles {
            h.stop_tx.send_replace(StopSignal::ServerShutdown);
        }

        if !handles.is_empty() {
            let deadline = Instant::now() + Duration::from_millis(800);
            while Instant::now() < deadline {
                if self.active.read().await.is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
        let _ = self.db.wal_checkpoint_passive();
    }

    pub async fn start_thread_run(
        &self,
        thread_id: &str,
        user_msg: ThreadMessage,
        mentioned_bot_ids: Vec<String>,
        mention_all: bool,
        target_bot_ids: Vec<String>,
    ) -> Result<(Option<broadcast::Receiver<RunEvent>>, Vec<ThreadStreamEvent>), (StatusCode, String)>
    {
        let scope_key = ("thread".to_string(), thread_id.to_string());
        if self.active.read().await.contains_key(&scope_key) {
            return Err((
                StatusCode::CONFLICT,
                "An agent run is already in progress for this thread.".to_string(),
            ));
        }

        let mut thread = self
            .db
            .get_thread(thread_id)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Thread not found".to_string()))?;

        // Best-effort ensure this thread has an isolated git worktree before bots run.
        if crate::worktrees::ensure_thread_worktree(&self.db, &thread).is_ok() {
            if let Ok(Some(refreshed)) = self.db.get_thread(&thread.id) {
                thread = refreshed;
            }
        }

        let all_bots = self
            .db
            .list_bots()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

        let user_msg_id = user_msg.id.clone();
        let mut initial_events = vec![ThreadStreamEvent::UserMessage { message: user_msg }];

        let mut invite_ids = mentioned_bot_ids.clone();
        for tid in &target_bot_ids {
            if !invite_ids.contains(tid) {
                invite_ids.push(tid.clone());
            }
        }
        for bot_id in invite_ids {
            let already_in = thread.participants.iter().any(|p| p.bot_id == bot_id);
            if !already_in {
                if let Ok(Some((participant, updated_thread))) =
                    self.db.add_thread_participant(&thread.id, &bot_id, false)
                {
                    thread = updated_thread;
                    initial_events.push(ThreadStreamEvent::ParticipantAdded {
                        participant: participant.clone(),
                        thread: thread.clone(),
                    });
                    if let Ok(sys_msg) = self.db.insert_thread_message(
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
                        initial_events.push(ThreadStreamEvent::SystemMessage { message: sys_msg });
                    }
                }
            }
        }

        let responders = orchestrator::select_thread_responders(
            &thread,
            &all_bots,
            &mentioned_bot_ids,
            mention_all,
            &target_bot_ids,
            &[],
        );

        if responders.is_empty() {
            let refreshed = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
            initial_events.push(ThreadStreamEvent::StreamComplete { thread: refreshed });
            return Ok((None, initial_events));
        }

        let is_main_thread = thread.parent_thread_id.is_none() && thread.decision_id.is_none();
        let pending_responders: VecDeque<String> = responders.into_iter().map(|b| b.id).collect();
        let checkpoint = RunCheckpointState::Thread(ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: user_msg_id.clone(),
            is_main_thread,
            pending_responders,
            active_responder_bot_id: None,
            active_responder_bot_ids: Vec::new(),
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: Vec::new(),
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: Vec::new(),
            resume_note: None,
            run_started_at: Utc::now().to_rfc3339(),
        });

        let handle = self
            .persist_and_register_run(
                "thread",
                &thread.id,
                Some(&user_msg_id),
                &checkpoint,
                None,
                None,
                None,
                Vec::new(),
                None,
                0,
            )
            .await?;

        let rx = handle.tx.subscribe();
        let manager = self.clone();
        let RunCheckpointState::Thread(thread_state) = checkpoint else {
            unreachable!();
        };
        let handle_for_task = handle.clone();
        tokio::spawn(async move {
            manager.execute_thread_run(handle_for_task, thread_state).await;
        });

        Ok((Some(rx), initial_events))
    }

    pub async fn start_kickoff_thread_run(&self, thread: Thread, mentioned_ids: Vec<String>) {
        if mentioned_ids.is_empty() {
            return;
        }
        let scope_key = ("thread".to_string(), thread.id.clone());
        if self.active.read().await.contains_key(&scope_key) {
            return;
        }
        let all_bots = self.db.list_bots().unwrap_or_default();
        let pending_responders: VecDeque<String> = mentioned_ids
            .into_iter()
            .filter(|id| {
                all_bots
                    .iter()
                    .any(|b| b.id == *id && b.role != "chief_of_staff")
            })
            .collect();
        if pending_responders.is_empty() {
            return;
        }

        let is_main_thread = thread.parent_thread_id.is_none() && thread.decision_id.is_none();
        let checkpoint = RunCheckpointState::Thread(ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: String::new(),
            is_main_thread,
            pending_responders,
            active_responder_bot_id: None,
            active_responder_bot_ids: Vec::new(),
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: Vec::new(),
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: Vec::new(),
            resume_note: None,
            run_started_at: Utc::now().to_rfc3339(),
        });

        if let Ok(handle) = self
            .persist_and_register_run(
                "thread",
                &thread.id,
                None,
                &checkpoint,
                None,
                None,
                None,
                Vec::new(),
                None,
                0,
            )
            .await
        {
            let RunCheckpointState::Thread(thread_state) = checkpoint else {
                unreachable!();
            };
            let manager = self.clone();
            tokio::spawn(async move {
                manager.execute_thread_run(handle, thread_state).await;
            });
        }
    }

    pub async fn start_bot_run(
        &self,
        bot_id: &str,
        user_msg: Message,
        is_chief: bool,
    ) -> Result<(broadcast::Receiver<RunEvent>, Vec<StreamEvent>), (StatusCode, String)> {
        let scope_key = ("bot".to_string(), bot_id.to_string());
        if self.active.read().await.contains_key(&scope_key) {
            return Err((
                StatusCode::CONFLICT,
                "An agent run is already in progress for this bot.".to_string(),
            ));
        }

        let bot = self
            .db
            .get_bot(bot_id)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Bot not found".to_string()))?;

        let user_msg_id = user_msg.id.clone();
        let initial_events = vec![
            StreamEvent::UserMessage { message: user_msg },
            StreamEvent::Thinking {},
        ];

        let checkpoint = RunCheckpointState::Bot(BotRunState {
            bot_id: bot.id.clone(),
            user_msg_id: user_msg_id.clone(),
            is_chief,
            resume_note: None,
        });

        let handle = self
            .persist_and_register_run(
                "bot",
                &bot.id,
                Some(&user_msg_id),
                &checkpoint,
                Some(bot.id.clone()),
                Some(bot.name.clone()),
                None,
                vec![working_bot_from_bot(&bot, None)],
                Some(thinking_snapshot_from_bot(&bot)),
                0,
            )
            .await?;

        let rx = handle.tx.subscribe();
        let manager = self.clone();
        let RunCheckpointState::Bot(bot_state) = checkpoint else {
            unreachable!();
        };
        let handle_for_task = handle.clone();
        tokio::spawn(async move {
            manager.execute_bot_run(handle_for_task, bot_state).await;
        });

        Ok((rx, initial_events))
    }

    #[allow(clippy::too_many_arguments)]
    async fn persist_and_register_run(
        &self,
        scope_type: &str,
        scope_id: &str,
        trigger_message_id: Option<&str>,
        checkpoint: &RunCheckpointState,
        active_bot_id: Option<String>,
        active_bot_name: Option<String>,
        active_activity: Option<String>,
        working_bots: Vec<WorkingBot>,
        thinking_bot: Option<ThreadThinkingBotSnapshot>,
        attempt_count: i64,
    ) -> Result<Arc<ActiveRunHandle>, (StatusCode, String)> {
        let state_json = serde_json::to_string(checkpoint)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("serialize run: {e}")))?;

        let record = self
            .db
            .create_agent_run(scope_type, scope_id, trigger_message_id, &state_json)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;

        let (tx, _) = broadcast::channel::<RunEvent>(256);
        let (stop_tx, _) = watch::channel(StopSignal::Running);
        let snapshot = Arc::new(RwLock::new(LiveRunSnapshot {
            working_bots,
            thinking_bot,
            streaming_text: String::new(),
            active_bot_id,
            active_bot_name,
            active_activity,
            attempt_count,
            updated_at: record.updated_at.clone(),
        }));

        let handle = Arc::new(ActiveRunHandle {
            run_id: record.id,
            scope_type: scope_type.to_string(),
            scope_id: scope_id.to_string(),
            trigger_message_id: record.trigger_message_id,
            created_at: record.created_at,
            tx,
            stop_tx,
            snapshot,
        });

        let mut guard = self.active.write().await;
        let key = (scope_type.to_string(), scope_id.to_string());
        if guard.contains_key(&key) {
            let _ = self
                .db
                .finish_agent_run(&handle.run_id, "cancelled", Some("Duplicate run conflict"));
            return Err((
                StatusCode::CONFLICT,
                "An agent run is already in progress.".to_string(),
            ));
        }
        guard.insert(key, handle.clone());
        Ok(handle)
    }

    pub async fn resume_interrupted_runs(&self) -> usize {
        let records = match self.db.list_running_agent_runs() {
            Ok(r) => r,
            Err(e) => {
                eprintln!("[runs] Failed to list running agent runs on startup: {e}");
                return 0;
            }
        };

        let mut resumed = 0usize;
        for record in records {
            if record.attempt_count >= MAX_RESUME_ATTEMPTS {
                if let Ok(RunCheckpointState::Thread(st)) =
                    serde_json::from_str::<RunCheckpointState>(&record.state_json)
                {
                    let mut pickup_ids = HashSet::new();
                    for handoff in st
                        .active_handoffs
                        .iter()
                        .chain(st.active_handoff.iter())
                        .chain(st.handoff_queue.iter())
                    {
                        if let Some(ref pickup_id) = handoff.pickup_message_id {
                            if pickup_ids.insert(pickup_id.clone()) {
                                let _ = mark_pickup_card_status(&self.db, pickup_id, "failed");
                            }
                        }
                    }
                }
                let _ = self.db.finish_agent_run(
                    &record.id,
                    "failed",
                    Some("Exceeded maximum resume attempts after restarts"),
                );
                continue;
            }

            let pre_resume_thread_state =
                match serde_json::from_str::<RunCheckpointState>(&record.state_json) {
                    Ok(RunCheckpointState::Thread(st)) => Some(st),
                    _ => None,
                };

            let scope_exists = match record.scope_type.as_str() {
                "thread" => self.db.get_thread(&record.scope_id).ok().flatten().is_some(),
                "bot" => self.db.get_bot(&record.scope_id).ok().flatten().is_some(),
                _ => false,
            };
            if !scope_exists {
                let _ = self
                    .db
                    .finish_agent_run(&record.id, "cancelled", Some("Target no longer exists"));
                continue;
            }

            let new_attempt = match self.db.increment_agent_run_attempt(&record.id) {
                Ok(n) => n,
                Err(_) => record.attempt_count + 1,
            };

            let checkpoint = match prepare_resumed_run_state(&record, new_attempt) {
                Ok(c) => c,
                Err(err) => {
                    let _ = self.db.finish_agent_run(&record.id, "failed", Some(&err));
                    continue;
                }
            };

            let state_json = match serde_json::to_string(&checkpoint) {
                Ok(s) => s,
                Err(err) => {
                    let _ = self
                        .db
                        .finish_agent_run(&record.id, "failed", Some(&err.to_string()));
                    continue;
                }
            };

            // Determine initial active bot snapshot for immediate UI visibility
            let mut active_bot_id: Option<String> = None;
            let mut active_bot_name: Option<String> = None;
            let mut active_activity: Option<String> = None;
            let mut working_bots: Vec<WorkingBot> = Vec::new();
            let mut thinking_bot: Option<ThreadThinkingBotSnapshot> = None;

            match &checkpoint {
                RunCheckpointState::Thread(st) => {
                    let mut seen_bot_ids = HashSet::new();
                    let mut push_bot =
                        |bot_id: &str, activity: Option<String>, cap: Option<usize>| {
                            if let Some(limit) = cap {
                                if working_bots.len() >= limit {
                                    return;
                                }
                            }
                            if !seen_bot_ids.insert(bot_id.to_string()) {
                                return;
                            }
                            if let Ok(Some(bot)) = self.db.get_bot(bot_id) {
                                let clean_act = activity.filter(|s| !s.trim().is_empty());
                                if active_bot_id.is_none() {
                                    active_bot_id = Some(bot.id.clone());
                                    active_bot_name = Some(bot.name.clone());
                                    active_activity = clean_act.clone();
                                    thinking_bot = Some(thinking_snapshot_from_bot(&bot));
                                }
                                working_bots.push(working_bot_from_bot(&bot, clean_act));
                            }
                        };

                    let has_pre_handoffs = pre_resume_thread_state
                        .as_ref()
                        .is_some_and(|pre| !pre.active_handoffs.is_empty() || pre.active_handoff.is_some());
                    let has_pre_responders = pre_resume_thread_state.as_ref().is_some_and(|pre| {
                        !pre.active_responder_bot_ids.is_empty()
                            || pre.active_responder_bot_id.is_some()
                    });

                    if has_pre_handoffs {
                        if let Some(ref pre) = pre_resume_thread_state {
                            for h in pre.active_handoffs.iter().chain(pre.active_handoff.iter()) {
                                push_bot(&h.to_bot_id, Some(h.task_summary.clone()), None);
                            }
                        }
                    } else if has_pre_responders {
                        if let Some(ref pre) = pre_resume_thread_state {
                            for bid in pre
                                .active_responder_bot_ids
                                .iter()
                                .chain(pre.active_responder_bot_id.iter())
                            {
                                push_bot(bid, None, None);
                            }
                        }
                    } else if !st.handoff_queue.is_empty() {
                        for h in st.handoff_queue.iter() {
                            push_bot(
                                &h.to_bot_id,
                                Some(h.task_summary.clone()),
                                Some(MAX_PARALLEL_AGENTS),
                            );
                        }
                    } else if !st.pending_responders.is_empty() {
                        let cap = if st.is_main_thread {
                            MAX_PARALLEL_AGENTS
                        } else {
                            1
                        };
                        for bid in st.pending_responders.iter() {
                            push_bot(bid, None, Some(cap));
                        }
                    }
                }
                RunCheckpointState::Bot(st) => {
                    if let Ok(Some(bot)) = self.db.get_bot(&st.bot_id) {
                        active_bot_id = Some(bot.id.clone());
                        active_bot_name = Some(bot.name.clone());
                        working_bots.push(working_bot_from_bot(&bot, None));
                        thinking_bot = Some(thinking_snapshot_from_bot(&bot));
                    }
                }
            }

            let _ = self.db.update_agent_run_checkpoint(
                &record.id,
                &state_json,
                active_bot_id.as_deref(),
                active_bot_name.as_deref(),
                active_activity.as_deref(),
                "",
            );

            let key = (record.scope_type.clone(), record.scope_id.clone());
            {
                let guard = self.active.read().await;
                if guard.contains_key(&key) {
                    continue;
                }
            }

            let (tx, _) = broadcast::channel::<RunEvent>(256);
            let (stop_tx, _) = watch::channel(StopSignal::Running);
            let snapshot = Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots,
                thinking_bot,
                streaming_text: String::new(),
                active_bot_id,
                active_bot_name,
                active_activity,
                attempt_count: new_attempt,
                updated_at: Utc::now().to_rfc3339(),
            }));

            let handle = Arc::new(ActiveRunHandle {
                run_id: record.id.clone(),
                scope_type: record.scope_type.clone(),
                scope_id: record.scope_id.clone(),
                trigger_message_id: record.trigger_message_id.clone(),
                created_at: record.created_at.clone(),
                tx,
                stop_tx,
                snapshot,
            });

            self.active.write().await.insert(key, handle.clone());

            let manager = self.clone();
            match checkpoint {
                RunCheckpointState::Thread(st) => {
                    tokio::spawn(async move {
                        manager.execute_thread_run(handle, st).await;
                    });
                }
                RunCheckpointState::Bot(st) => {
                    tokio::spawn(async move {
                        manager.execute_bot_run(handle, st).await;
                    });
                }
            }
            resumed += 1;
        }
        resumed
    }

    async fn remove_active(&self, scope_type: &str, scope_id: &str, run_id: &str) {
        let mut guard = self.active.write().await;
        let key = (scope_type.to_string(), scope_id.to_string());
        if let Some(existing) = guard.get(&key) {
            if existing.run_id == run_id {
                guard.remove(&key);
            }
        }
    }

    async fn update_snapshot(
        &self,
        handle: &ActiveRunHandle,
        working_bots: Vec<WorkingBot>,
        thinking_bot: Option<ThreadThinkingBotSnapshot>,
        streaming_text: Option<String>,
        active_bot_id: Option<String>,
        active_bot_name: Option<String>,
        active_activity: Option<String>,
    ) {
        let mut snap = handle.snapshot.write().await;
        snap.working_bots = working_bots;
        snap.thinking_bot = thinking_bot;
        if let Some(text) = streaming_text {
            snap.streaming_text = text;
        }
        snap.active_bot_id = active_bot_id;
        snap.active_bot_name = active_bot_name;
        snap.active_activity = active_activity;
        snap.updated_at = Utc::now().to_rfc3339();
    }

    fn checkpoint_thread_state(
        &self,
        run_id: &str,
        state: &ThreadRunState,
        active_bot_id: Option<&str>,
        active_bot_name: Option<&str>,
        active_activity: Option<&str>,
        partial_output: &str,
    ) {
        let wrapper = RunCheckpointState::Thread(state.clone());
        if let Ok(json_str) = serde_json::to_string(&wrapper) {
            let _ = self.db.update_agent_run_checkpoint(
                run_id,
                &json_str,
                active_bot_id,
                active_bot_name,
                active_activity,
                partial_output,
            );
        }
    }

    fn checkpoint_bot_state(
        &self,
        run_id: &str,
        state: &BotRunState,
        active_bot_id: Option<&str>,
        active_bot_name: Option<&str>,
        partial_output: &str,
    ) {
        let wrapper = RunCheckpointState::Bot(state.clone());
        if let Ok(json_str) = serde_json::to_string(&wrapper) {
            let _ = self.db.update_agent_run_checkpoint(
                run_id,
                &json_str,
                active_bot_id,
                active_bot_name,
                None,
                partial_output,
            );
        }
    }

    fn build_thread_history_snapshot(
        &self,
        thread_id: &str,
        run_started_at: &str,
        turn_transcript: &[ThreadMessage],
    ) -> Vec<ThreadMessage> {
        let run_started_dt = chrono::DateTime::parse_from_rfc3339(run_started_at).ok();
        let mut history: Vec<ThreadMessage> = self
            .db
            .list_thread_messages(thread_id)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|mut m| {
                if is_internal_agent_chatter_msg(&m) {
                    // Keep prior-run agent chatter (truncated) so agents retain plan/execution
                    // context across turns and pauses, while skipping current-run chatter
                    // (which is appended from turn_transcript below).
                    if is_at_or_after_run_start(&m.created_at, run_started_at, run_started_dt) {
                        return None;
                    }
                    if m.content.chars().count() > 1500 {
                        let cut: String = m.content.chars().take(1499).collect();
                        m.content = format!("{}…", cut.trim_end());
                    }
                }
                Some(m)
            })
            .collect();
        history.extend(turn_transcript.iter().cloned());
        history
    }

    async fn emit_wave_start(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread_id: &str,
        working: &[WorkingBot],
        bots: &[Bot],
    ) {
        let first_thinking = bots.first().map(thinking_snapshot_from_bot);
        let first_id = working.first().map(|w| w.id.clone());
        let first_name = working.first().map(|w| w.name.clone());
        let first_act = working.first().and_then(|w| w.activity.clone());
        self.update_snapshot(
            handle,
            working.to_vec(),
            first_thinking,
            Some(String::new()),
            first_id,
            first_name,
            first_act,
        )
        .await;

        for responder in bots {
            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotThinking {
                bot_id: responder.id.clone(),
                bot_name: responder.name.clone(),
                bot_shape: responder.shape.clone(),
                bot_color: responder.color.clone(),
                bot_provider: responder.provider.clone(),
            }));
        }
        let _ = handle
            .tx
            .send(RunEvent::Thread(ThreadStreamEvent::WorkingBotsUpdated {
                thread_id: thread_id.to_string(),
                bots: working.to_vec(),
            }));
    }

    async fn emit_remaining_working(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread_id: &str,
        active_working: &[WorkingBot],
        all_bots: &[Bot],
    ) {
        let next_thinking = active_working
            .first()
            .and_then(|w| all_bots.iter().find(|b| b.id == w.id).map(thinking_snapshot_from_bot));
        self.update_snapshot(
            handle,
            active_working.to_vec(),
            next_thinking,
            Some(String::new()),
            active_working.first().map(|w| w.id.clone()),
            active_working.first().map(|w| w.name.clone()),
            active_working.first().and_then(|w| w.activity.clone()),
        )
        .await;
        let _ = handle
            .tx
            .send(RunEvent::Thread(ThreadStreamEvent::WorkingBotsUpdated {
                thread_id: thread_id.to_string(),
                bots: active_working.to_vec(),
            }));
    }

    fn finish_cancelled_thread_run(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread: &mut Thread,
        pickup_ids_to_cancel: &[String],
    ) {
        for pickup_id in pickup_ids_to_cancel {
            if let Some(updated_pickup) = mark_pickup_card_status(&self.db, pickup_id, "cancelled") {
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::MessageUpdated {
                        message: updated_pickup,
                    }));
            }
        }
        let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
        *thread = self
            .db
            .get_thread(&thread.id)
            .ok()
            .flatten()
            .unwrap_or_else(|| thread.clone());
        let _ = handle
            .tx
            .send(RunEvent::Thread(ThreadStreamEvent::StreamComplete {
                thread: thread.clone(),
            }));
    }

    #[allow(clippy::too_many_arguments)]
    fn post_subchat_outcome_to_parent(
        &self,
        handle: &Arc<ActiveRunHandle>,
        sub_thread: &Thread,
        root_thread_id: &str,
        responder: &Bot,
        body: &str,
        summary: &str,
        art_ids: &[String],
    ) -> Option<ThreadMessage> {
        // Decision-settling side threads never auto-post raw chat as `outcome_card`;
        // only the settled `decision_resolved` outcome goes to the main chat.
        if sub_thread.decision_id.is_some() {
            return None;
        }
        let mut meta = json!({
            "kind": "outcome_card",
            "status": "completed",
            "summary": summary,
            "source_thread_id": sub_thread.id,
            "source_thread_title": sub_thread.title,
            "source_kind": if sub_thread.decision_id.is_some() { "decision" } else { "side_thread" },
        });
        if let Some(ref dec_id) = sub_thread.decision_id {
            meta["decision_id"] = json!(dec_id);
        } else {
            meta["side_thread_id"] = json!(sub_thread.id);
        }

        let Ok(mut outcome_msg) = self.db.insert_thread_message(
            root_thread_id,
            "bot",
            Some(responder.id.clone()),
            &responder.name,
            Some(responder.shape.clone()),
            Some(responder.color.clone()),
            responder.provider.clone(),
            body,
            None,
            vec![],
            vec![],
            Some(meta),
            true,
        ) else {
            return None;
        };

        if !art_ids.is_empty() {
            let attached = self
                .db
                .attach_artifacts_to_message(art_ids, &outcome_msg.id)
                .unwrap_or_default();
            outcome_msg.artifacts = attached;
        }
        if let Ok(Some(updated_root)) = self.db.get_thread(root_thread_id) {
            let _ = handle.tx.send(RunEvent::Thread(
                ThreadStreamEvent::ParentOutcomePosted {
                    message: outcome_msg.clone(),
                    thread: updated_root,
                },
            ));
        }
        trigger_background_guide_sync(self.db.clone(), root_thread_id.to_string());
        Some(outcome_msg)
    }

    fn update_and_broadcast_workflow_tasks(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread: &mut Thread,
        mutate: impl FnOnce(&mut ThreadWorkflow),
    ) {
        let Some(mut wf) = thread.workflow.clone() else {
            return;
        };
        let prev_tasks = wf.tasks.clone();
        let prev_stage = wf.stage.clone();
        mutate(&mut wf);
        if wf.tasks != prev_tasks || wf.stage != prev_stage {
            wf.updated_at = Utc::now().to_rfc3339();
            if let Ok(Some(updated_thread)) =
                self.db.update_thread_workflow(&thread.id, Some(&wf))
            {
                *thread = updated_thread;
                let _ = handle.tx.send(RunEvent::Thread(
                    ThreadStreamEvent::WorkflowUpdated {
                        thread: thread.clone(),
                    },
                ));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_turn_workflow_task_updates(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread: &mut Thread,
        responder: &Bot,
        all_bots: &[Bot],
        final_content: &str,
        reply_mentions: &[String],
        parsed_task_updates: Option<&orchestrator::TaskUpdatePayload>,
        turn_status: &str,
    ) {
        let explicit_handoff_to_id =
            resolve_chatter_recipient(&responder.id, reply_mentions, all_bots);
        self.update_and_broadcast_workflow_tasks(handle, thread, |wf| {
            let stage = wf.stage.clone();
            orchestrator::advance_workflow_tasks_for_turn(
                &mut wf.tasks,
                responder,
                &stage,
                turn_status,
            );
            if let Some(updates) = parsed_task_updates {
                orchestrator::apply_task_updates(&mut wf.tasks, updates, all_bots);
            } else if stage == "implementing" && turn_status != "failed" {
                let handoff_recipient_bot = explicit_handoff_to_id
                    .as_deref()
                    .and_then(|bid| all_bots.iter().find(|b| b.id == bid));
                let hands_off_to_implementer = handoff_recipient_bot
                    .map(|b| b.role != "chief_of_staff" && b.id != responder.id)
                    .unwrap_or(false);
                let is_planner_or_kickoff =
                    llm::is_tech_lead_bot(responder) || hands_off_to_implementer;
                if is_planner_or_kickoff
                    && orchestrator::can_expand_coarse_tasks_from_plan(&wf.tasks)
                {
                    let default_owner = handoff_recipient_bot
                        .filter(|b| b.role != "chief_of_staff")
                        .map(|b| b.name.as_str())
                        .or_else(|| {
                            if llm::is_tech_lead_bot(responder) {
                                all_bots
                                    .iter()
                                    .find(|b| llm::is_builder_bot(b))
                                    .map(|b| b.name.as_str())
                            } else {
                                Some(responder.name.as_str())
                            }
                        });
                    let plan_steps = orchestrator::extract_logical_steps_from_plan(
                        final_content,
                        default_owner,
                        all_bots,
                    );
                    if plan_steps.len() >= 2 {
                        orchestrator::expand_workflow_tasks_from_plan_steps(
                            &mut wf.tasks,
                            &plan_steps,
                            all_bots,
                        );
                    }
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn process_main_thread_responder_output(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread: &mut Thread,
        all_bots: &[Bot],
        root_thread_id: &str,
        state: &mut ThreadRunState,
        responder: &Bot,
        full_text: &str,
        tool_art_ids: &[String],
    ) {
        let (stripped_content, artifact_blocks) = artifacts::parse_artifact_blocks(full_text);
        let clean_prose = orchestrator::strip_acp_activity_markers(&stripped_content);
        let (after_goal_prose, parsed_goal_assessment) =
            orchestrator::parse_goal_assessment(&clean_prose);
        let (after_spec_prose, parsed_spec_draft) =
            orchestrator::parse_spec_draft(&after_goal_prose);
        let (visible_prose, parsed_task_updates) =
            orchestrator::parse_task_updates(&after_spec_prose);
        let final_content = if visible_prose.trim().is_empty() {
            if !artifact_blocks.is_empty() {
                "Opened in Viewer.".to_string()
            } else if let Some(ref g) = parsed_goal_assessment {
                g.goal.clone()
            } else if parsed_spec_draft.is_some() {
                "Drafted implementation spec for review.".to_string()
            } else {
                "Done.".to_string()
            }
        } else {
            visible_prose
        };
        let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, all_bots);

        state.turn_transcript.push(ThreadMessage {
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
        *state.reply_counts.entry(responder.id.clone()).or_insert(0) += 1;

        let to_bot_id = resolve_chatter_recipient(&responder.id, &reply_mentions, all_bots);
        let handoff_lbl = if to_bot_id.is_some() {
            Some("Handoff")
        } else {
            None
        };
        persist_agent_chatter(
            &self.db,
            thread,
            handle,
            responder,
            to_bot_id.as_deref(),
            handoff_lbl,
            &final_content,
            None,
            &reply_mentions,
        );

        let extracted = orchestrator::extract_decisions_from_markdown(&final_content);
        let cleaned = orchestrator::strip_decision_sections(&final_content);
        let sig = orchestrator::extract_status_summary(&final_content, &responder.name);

        let mut emitted_workflow_card = false;
        let mut decisions_already_handled = false;
        let mut simple_goal_fallback_bot_ids: Vec<String> = Vec::new();
        let mut simple_goal_text: Option<String> = None;

        let had_goal_assessment = parsed_goal_assessment.is_some();
        let had_spec_draft = parsed_spec_draft.is_some();

        if let Some(assessment) = parsed_goal_assessment {
            let prev_workflow = thread.workflow.clone();
            let prev_goal = prev_workflow
                .as_ref()
                .map(|w| w.goal.trim().to_string())
                .filter(|s| !s.is_empty());
            let prev_auto_title = prev_workflow
                .as_ref()
                .and_then(|w| w.auto_thread_title.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let (rec_team_id, rec_team_name, rec_bot_ids, rec_bot_names) =
                resolve_recommended_team_and_bots(
                    &self.db,
                    all_bots,
                    assessment.recommended_team.as_deref(),
                    &assessment.recommended_agents,
                );
            let needs_grill = orchestrator::is_complex_assessment(&assessment);
            let stage = if needs_grill {
                "grilling".to_string()
            } else {
                "implementing".to_string()
            };
            let all_recommended_present = !rec_bot_ids.is_empty()
                && rec_bot_ids
                    .iter()
                    .all(|bid| thread.participants.iter().any(|p| p.bot_id == *bid));
            let mut team_applied = all_recommended_present;

            if !needs_grill && !rec_bot_ids.is_empty() {
                for bid in &rec_bot_ids {
                    if !thread.participants.iter().any(|p| p.bot_id == *bid) {
                        if let Ok(Some((participant, updated_thread))) =
                            self.db.add_thread_participant(&thread.id, bid, false)
                        {
                            *thread = updated_thread;
                            let _ = handle.tx.send(RunEvent::Thread(
                                ThreadStreamEvent::ParticipantAdded {
                                    participant,
                                    thread: thread.clone(),
                                },
                            ));
                        }
                    }
                }
                let has_thread_tech_lead = thread.participants.iter().any(|p| {
                    all_bots
                        .iter()
                        .any(|b| b.id == p.bot_id && llm::is_tech_lead_bot(b))
                });
                let is_simple_low_risk = assessment.difficulty.trim().eq_ignore_ascii_case("simple")
                    && assessment.risk.trim().eq_ignore_ascii_case("low");
                let has_rec_builder = rec_bot_ids.iter().any(|bid| {
                    all_bots
                        .iter()
                        .any(|b| b.id == *bid && llm::is_builder_bot(b))
                });
                let defer_builder_to_lead =
                    !is_simple_low_risk && has_thread_tech_lead && !llm::is_tech_lead_bot(responder);
                for bid in &rec_bot_ids {
                    if bid != &responder.id && !simple_goal_fallback_bot_ids.contains(bid) {
                        if let Some(bot_info) = all_bots.iter().find(|b| b.id == *bid) {
                            if bot_info.role == "chief_of_staff" {
                                continue;
                            }
                            if is_simple_low_risk
                                && has_rec_builder
                                && llm::is_tech_lead_bot(bot_info)
                            {
                                continue;
                            }
                            if defer_builder_to_lead && llm::is_builder_bot(bot_info) {
                                continue;
                            }
                            simple_goal_fallback_bot_ids.push(bid.clone());
                        }
                    }
                }
                if defer_builder_to_lead && simple_goal_fallback_bot_ids.is_empty() {
                    if let Some(lead_p) = thread.participants.iter().find(|p| {
                        p.bot_id != responder.id
                            && all_bots
                                .iter()
                                .any(|b| b.id == p.bot_id && llm::is_tech_lead_bot(b))
                    }) {
                        simple_goal_fallback_bot_ids.push(lead_p.bot_id.clone());
                    }
                }
                team_applied = true;
                simple_goal_text = Some(assessment.goal.clone());
            }

            let prev_tasks = prev_workflow
                .as_ref()
                .map(|pw| pw.tasks.clone())
                .unwrap_or_default();
            let mut wf_tasks = if !assessment.tasks.is_empty() || prev_tasks.is_empty() {
                orchestrator::build_workflow_tasks_from_assessment(&assessment, all_bots)
            } else {
                prev_tasks
            };
            if let Some(ref updates) = parsed_task_updates {
                orchestrator::apply_task_updates(&mut wf_tasks, updates, all_bots);
            }

            let mut wf = ThreadWorkflow {
                stage,
                goal: assessment.goal.clone(),
                context_summary: assessment.context_summary.clone(),
                difficulty: assessment.difficulty.clone(),
                risk: assessment.risk.clone(),
                needs_grill,
                rationale: assessment.rationale.clone(),
                recommended_team_id: rec_team_id,
                recommended_team_name: rec_team_name,
                recommended_bot_ids: rec_bot_ids,
                recommended_bot_names: rec_bot_names,
                team_applied,
                goal_version: prev_workflow
                    .as_ref()
                    .map(|pw| {
                        if !pw.goal.trim().is_empty()
                            && !pw.goal.trim().eq_ignore_ascii_case(assessment.goal.trim())
                        {
                            pw.goal_version.max(1) + 1
                        } else {
                            pw.goal_version.max(1)
                        }
                    })
                    .unwrap_or(1),
                auto_thread_title: prev_auto_title.clone(),
                tasks: wf_tasks,
                updated_at: Utc::now().to_rfc3339(),
                ..Default::default()
            };

            if let Ok(Some(renamed_thread)) = self.db.sync_thread_title_from_goal(
                thread,
                &mut wf,
                prev_goal.as_deref(),
                prev_auto_title.as_deref(),
                assessment.thread_title.as_deref(),
            ) {
                *thread = renamed_thread;
            }

            if let Ok(Some(updated_thread)) =
                self.db.update_thread_workflow(&thread.id, Some(&wf))
            {
                *thread = updated_thread;
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::WorkflowUpdated {
                        thread: thread.clone(),
                    }));
            }

            if let Ok(mut goal_msg) = self.db.insert_thread_message(
                &thread.id,
                "bot",
                Some(responder.id.clone()),
                &responder.name,
                Some(responder.shape.clone()),
                Some(responder.color.clone()),
                responder.provider.clone(),
                &wf.goal,
                None,
                vec![],
                vec![],
                Some(json!({
                    "kind": "goal_card",
                    "workflow": wf,
                    "summary": wf.goal
                })),
                true,
            ) {
                let attached = self
                    .db
                    .attach_artifacts_to_message(tool_art_ids, &goal_msg.id)
                    .unwrap_or_default();
                goal_msg.artifacts = attached;
                *thread = self
                    .db
                    .get_thread(&thread.id)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| thread.clone());
                let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                    message: goal_msg.clone(),
                    thread: thread.clone(),
                }));
                emitted_workflow_card = true;

                if needs_grill {
                    let mut combined_questions = assessment.grill_questions;
                    for ex in &extracted {
                        if !combined_questions
                            .iter()
                            .any(|q| q.title.eq_ignore_ascii_case(&ex.title))
                        {
                            combined_questions.push(ex.clone());
                        }
                    }
                    if !combined_questions.is_empty() {
                        decisions_already_handled = true;
                        if let Ok((all_matched, newly_created)) =
                            self.db.ensure_decisions_from_extracted(
                                &thread.id,
                                Some(&goal_msg.id),
                                &combined_questions,
                                None,
                            )
                        {
                            if !all_matched.is_empty() {
                                if let Ok(all_decisions) =
                                    self.db.list_thread_decisions(root_thread_id, None)
                                {
                                    let _ = handle.tx.send(RunEvent::Thread(
                                        ThreadStreamEvent::DecisionsUpdated {
                                            thread_id: root_thread_id.to_string(),
                                            decisions: all_decisions,
                                        },
                                    ));
                                }
                            }
                            for dec in newly_created {
                                if let Ok(dec_msg) = self.db.insert_thread_message(
                                    &thread.id,
                                    "bot",
                                    Some(responder.id.clone()),
                                    &responder.name,
                                    Some(responder.shape.clone()),
                                    Some(responder.color.clone()),
                                    responder.provider.clone(),
                                    &dec.title,
                                    Some(goal_msg.id.clone()),
                                    vec![],
                                    vec![],
                                    Some(json!({
                                        "kind": "decision_needed",
                                        "decision_kind": "grill",
                                        "decision_id": dec.id,
                                        "decision_title": dec.title,
                                        "summary": dec.summary,
                                        "status": dec.status
                                    })),
                                    true,
                                ) {
                                    *thread = self
                                        .db
                                        .get_thread(&thread.id)
                                        .ok()
                                        .flatten()
                                        .unwrap_or_else(|| thread.clone());
                                    let _ = handle.tx.send(RunEvent::Thread(
                                        ThreadStreamEvent::BotDone {
                                            message: dec_msg,
                                            thread: thread.clone(),
                                        },
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(spec_md) = parsed_spec_draft {
            let mut wf = thread.workflow.clone().unwrap_or_else(|| ThreadWorkflow {
                stage: "spec_review".to_string(),
                goal: thread.title.clone(),
                context_summary: thread.topic.clone(),
                difficulty: "moderate".to_string(),
                risk: "medium".to_string(),
                needs_grill: true,
                updated_at: Utc::now().to_rfc3339(),
                ..Default::default()
            });
            wf.stage = "spec_review".to_string();
            wf.spec_markdown = spec_md.clone();
            wf.spec_approved_at = None;
            orchestrator::advance_workflow_tasks_for_turn(
                &mut wf.tasks,
                responder,
                "spec_review",
                "completed",
            );
            if let Some(ref updates) = parsed_task_updates {
                orchestrator::apply_task_updates(&mut wf.tasks, updates, all_bots);
            }
            wf.updated_at = Utc::now().to_rfc3339();

            let settled_count = self
                .db
                .list_thread_decisions(root_thread_id, None)
                .map(|ds| ds.iter().filter(|d| d.status == "resolved").count())
                .unwrap_or(0);

            if let Ok(mut spec_msg) = self.db.insert_thread_message(
                &thread.id,
                "bot",
                Some(responder.id.clone()),
                &responder.name,
                Some(responder.shape.clone()),
                Some(responder.color.clone()),
                responder.provider.clone(),
                &spec_md,
                None,
                vec![],
                vec![],
                Some(json!({
                    "kind": "spec_card",
                    "spec_markdown": spec_md,
                    "goal": wf.goal,
                    "difficulty": wf.difficulty,
                    "risk": wf.risk,
                    "recommended_team_name": wf.recommended_team_name,
                    "recommended_bot_names": wf.recommended_bot_names,
                    "settled_decision_count": settled_count
                })),
                true,
            ) {
                wf.spec_message_id = Some(spec_msg.id.clone());
                if let Ok(Some(updated_thread)) =
                    self.db.update_thread_workflow(&thread.id, Some(&wf))
                {
                    *thread = updated_thread;
                }
                let attached = self
                    .db
                    .attach_artifacts_to_message(tool_art_ids, &spec_msg.id)
                    .unwrap_or_default();
                spec_msg.artifacts = attached;
                *thread = self
                    .db
                    .get_thread(&thread.id)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| thread.clone());
                let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                    message: spec_msg,
                    thread: thread.clone(),
                }));
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::WorkflowUpdated {
                        thread: thread.clone(),
                    }));
                emitted_workflow_card = true;
            }
        }

        let status_text = if cleaned.trim().is_empty() {
            String::new()
        } else if cleaned.trim().chars().count() <= 280 && reply_mentions.is_empty() {
            cleaned.trim().to_string()
        } else {
            sig.summary.clone()
        };

        let has_artifacts = !artifact_blocks.is_empty() || !tool_art_ids.is_empty();
        let is_actionable_blocker = sig.status == "blocked";
        let is_direct_user_reply = extracted.is_empty()
            && reply_mentions.is_empty()
            && sig.status != "in_progress"
            && !orchestrator::is_trivial_status_text(&status_text);

        let mut status_msg_id: Option<String> = None;
        if !emitted_workflow_card
            && (is_actionable_blocker || has_artifacts || is_direct_user_reply)
        {
            let effective_text = if status_text.is_empty() {
                "Shared an artifact in the Viewer.".to_string()
            } else {
                status_text
            };
            if let Ok(mut status_msg) = self.db.insert_thread_message(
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
                let mut attached = self
                    .db
                    .attach_artifacts_to_message(tool_art_ids, &status_msg.id)
                    .unwrap_or_default();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &self.db,
                        "thread",
                        Some(root_thread_id),
                        Some(&status_msg.id),
                        Some(&responder.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        attached.push(art.clone());
                        let _ = handle.tx.send(RunEvent::Thread(
                            ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            },
                        ));
                    }
                }
                status_msg.artifacts = attached;
                *thread = self
                    .db
                    .get_thread(&thread.id)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| thread.clone());
                let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                    message: status_msg,
                    thread: thread.clone(),
                }));
            }
        }

        if !decisions_already_handled && !extracted.is_empty() {
            if let Ok((all_matched, newly_created)) = self.db.ensure_decisions_from_extracted(
                &thread.id,
                status_msg_id.as_deref(),
                &extracted,
                None,
            ) {
                if !all_matched.is_empty() {
                    if let Ok(all_decisions) = self.db.list_thread_decisions(root_thread_id, None) {
                        let _ = handle.tx.send(RunEvent::Thread(
                            ThreadStreamEvent::DecisionsUpdated {
                                thread_id: root_thread_id.to_string(),
                                decisions: all_decisions,
                            },
                        ));
                    }
                }
                for dec in newly_created {
                    if let Ok(dec_msg) = self.db.insert_thread_message(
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
                        *thread = self
                            .db
                            .get_thread(&thread.id)
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| thread.clone());
                        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                            message: dec_msg,
                            thread: thread.clone(),
                        }));
                    }
                }
            }
        }

        if !had_goal_assessment && !had_spec_draft {
            let turn_status = if sig.status == "blocked" || !extracted.is_empty() {
                "blocked"
            } else {
                "completed"
            };
            self.apply_turn_workflow_task_updates(
                handle,
                thread,
                responder,
                all_bots,
                &final_content,
                &reply_mentions,
                parsed_task_updates.as_ref(),
                turn_status,
            );
        }

        let handoff_source_id = status_msg_id
            .as_deref()
            .unwrap_or(state.user_msg_id.as_str())
            .to_string();
        if !workflow_blocks_handoffs(thread) {
            let before_count = state.handoff_queue.len();
            enqueue_handoffs(
                responder,
                &handoff_source_id,
                &final_content,
                &reply_mentions,
                0,
                thread,
                all_bots,
                state,
            );
            if state.handoff_queue.len() == before_count {
                if let Some(goal_str) = simple_goal_text {
                    for bot_id in simple_goal_fallback_bot_ids {
                        if state.queued_bot_ids.contains(&bot_id)
                            || state.reply_counts.get(&bot_id).copied().unwrap_or(0) > 0
                        {
                            continue;
                        }
                        state.queued_bot_ids.insert(bot_id.clone());
                        state.handoff_queue.push_back(PersistedHandoffTask {
                            from_bot_id: responder.id.clone(),
                            source_message_id: handoff_source_id.clone(),
                            to_bot_id: bot_id,
                            task_summary: goal_str.clone(),
                            hop: 1,
                            pickup_message_id: None,
                        });
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn process_handoff_output(
        &self,
        handle: &Arc<ActiveRunHandle>,
        thread: &mut Thread,
        all_bots: &[Bot],
        root_thread_id: &str,
        current_side_thread_id: Option<&str>,
        state: &mut ThreadRunState,
        out: ParallelHandoffOutput,
    ) -> HandoffOutcomeInfo {
        let ParallelHandoffOutput {
            item:
                PreparedHandoffItem {
                    task,
                    responder,
                    pickup_msg,
                },
            full_text,
            clean_prose,
            task_updates,
            artifact_blocks,
            tool_art_ids,
            had_error: _,
            stop_reason: _,
        } = out;

        let (visible_prose, explicit_outcome) =
            orchestrator::parse_implementation_outcome(&clean_prose);
        if explicit_outcome.is_some() {
            integrations::evict_acp_sessions_by_scope_prefix(&format!("thread:{}:", thread.id))
                .await;
        }
        let (visible_prose, explicit_decision_resolution) =
            orchestrator::parse_decision_resolution(&visible_prose);
        let final_content = if visible_prose.trim().is_empty() {
            if let Some(ref res_text) = explicit_decision_resolution {
                res_text.clone()
            } else if let Some(ref outcome_text) = explicit_outcome {
                outcome_text.clone()
            } else if !artifact_blocks.is_empty() {
                "Opened in Viewer.".to_string()
            } else {
                "Done.".to_string()
            }
        } else {
            visible_prose
        };
        let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, all_bots);

        state.turn_transcript.push(ThreadMessage {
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
        *state.reply_counts.entry(responder.id.clone()).or_insert(0) += 1;

        let next_to_bot = resolve_chatter_recipient(&responder.id, &reply_mentions, all_bots)
            .or_else(|| Some(task.from_bot_id.clone()));
        let chatter_label = if task.task_summary.trim().is_empty() {
            Some("Work update")
        } else {
            Some(task.task_summary.as_str())
        };
        persist_agent_chatter(
            &self.db,
            thread,
            handle,
            &responder,
            next_to_bot.as_deref(),
            chatter_label,
            &final_content,
            Some(task.source_message_id.clone()),
            &reply_mentions,
        );

        let sig = orchestrator::extract_status_summary(&final_content, &responder.name);
        let final_status = if sig.status == "blocked" {
            "blocked"
        } else {
            "completed"
        };

        let mut all_art_ids = tool_art_ids.clone();
        let pickup_msg_id = pickup_msg.as_ref().map(|m| m.id.clone());
        if let Some(ref pmsg) = pickup_msg {
            let mut pickup_meta = pmsg.metadata.clone().unwrap_or_else(|| json!({}));
            if let Some(obj) = pickup_meta.as_object_mut() {
                obj.insert("status".to_string(), json!(final_status));
                if !sig.summary.is_empty() {
                    obj.insert("outcome_summary".to_string(), json!(sig.summary));
                }
            }
            if let Ok(Some(mut updated_pickup)) =
                self.db.update_thread_message_metadata(&pmsg.id, pickup_meta)
            {
                let mut attached = self
                    .db
                    .attach_artifacts_to_message(&tool_art_ids, &pmsg.id)
                    .unwrap_or_default();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &self.db,
                        "thread",
                        Some(root_thread_id),
                        Some(&pmsg.id),
                        Some(&responder.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        all_art_ids.push(art.id.clone());
                        attached.push(art.clone());
                        let _ = handle.tx.send(RunEvent::Thread(
                            ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            },
                        ));
                    }
                }
                updated_pickup.artifacts = attached;
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::MessageUpdated {
                        message: updated_pickup,
                    }));
            }
        } else if !artifact_blocks.is_empty() {
            let persisted = artifacts::persist_parsed_artifact_blocks(
                &self.db,
                "thread",
                Some(root_thread_id),
                None,
                Some(&responder.id),
                &artifact_blocks,
            );
            for (art, auto_open) in persisted {
                all_art_ids.push(art.id.clone());
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::ArtifactCreated {
                        artifact: art,
                        auto_open,
                    }));
            }
        }

        let mut created_open_decision = false;
        if thread.decision_id.is_none() {
            let extracted = orchestrator::extract_decisions_from_markdown(&final_content);
            if !extracted.is_empty() {
                if let Ok((all_matched, newly_created)) = self.db.ensure_decisions_from_extracted(
                    root_thread_id,
                    pickup_msg_id.as_deref(),
                    &extracted,
                    current_side_thread_id,
                ) {
                    if !newly_created.is_empty() {
                        created_open_decision = true;
                    }
                    if !all_matched.is_empty() {
                        if let Ok(all_decisions) =
                            self.db.list_thread_decisions(root_thread_id, None)
                        {
                            let _ = handle.tx.send(RunEvent::Thread(
                                ThreadStreamEvent::DecisionsUpdated {
                                    thread_id: root_thread_id.to_string(),
                                    decisions: all_decisions,
                                },
                            ));
                        }
                    }
                    for dec in newly_created {
                        if let Ok(dec_msg) = self.db.insert_thread_message(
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
                            *thread = self
                                .db
                                .get_thread(&thread.id)
                                .ok()
                                .flatten()
                                .unwrap_or_else(|| thread.clone());
                            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                                message: dec_msg,
                                thread: thread.clone(),
                            }));
                        }
                    }
                }
            }
        }

        let is_blocked =
            sig.status == "blocked" || sig.status == "failed" || created_open_decision;
        if state.is_main_thread {
            let turn_status = if sig.status == "failed" {
                "failed"
            } else if is_blocked {
                "blocked"
            } else {
                "completed"
            };
            self.apply_turn_workflow_task_updates(
                handle,
                thread,
                &responder,
                all_bots,
                &final_content,
                &reply_mentions,
                task_updates.as_ref(),
                turn_status,
            );
        }

        let next_source_id = pickup_msg_id
            .as_deref()
            .unwrap_or(task.source_message_id.as_str())
            .to_string();
        if !workflow_blocks_handoffs(thread) {
            enqueue_handoffs(
                &responder,
                &next_source_id,
                &final_content,
                &reply_mentions,
                task.hop,
                thread,
                all_bots,
                state,
            );
        }

        HandoffOutcomeInfo {
            responder,
            raw_full_text: full_text,
            final_content,
            explicit_outcome,
            explicit_decision_resolution,
            all_art_ids,
            is_blocked,
        }
    }

    async fn execute_thread_run(&self, handle: Arc<ActiveRunHandle>, state: ThreadRunState) {
        self.execute_thread_run_inner(&handle, state).await;
        self.remove_active(&handle.scope_type, &handle.scope_id, &handle.run_id)
            .await;
    }

    async fn execute_thread_run_inner(
        &self,
        handle: &Arc<ActiveRunHandle>,
        mut state: ThreadRunState,
    ) {
        let Some(mut thread) = self.db.get_thread(&state.thread_id).ok().flatten() else {
            let _ = self
                .db
                .finish_agent_run(&handle.run_id, "cancelled", Some("Thread not found"));
            return;
        };

        // Best-effort ensure isolated git worktree before executing bot turns.
        if crate::worktrees::ensure_thread_worktree(&self.db, &thread).is_ok() {
            if let Ok(Some(refreshed)) = self.db.get_thread(&thread.id) {
                thread = refreshed;
            }
        }

        let all_bots = self.db.list_bots().unwrap_or_default();
        let settings = self.db.get_settings().unwrap_or_default();
        let root_thread_id = thread
            .parent_thread_id
            .clone()
            .unwrap_or_else(|| thread.id.clone());
        let current_side_thread_id =
            if thread.parent_thread_id.is_some() && thread.decision_id.is_none() {
                Some(thread.id.clone())
            } else {
                None
            };
        let trigger_user_text = self
            .db
            .get_thread_message(&state.user_msg_id)
            .ok()
            .flatten()
            .map(|m| m.content)
            .unwrap_or_default();
        let mut subchat_candidates: Vec<SubchatOutcomeCandidate> = Vec::new();
        let mut explicit_decision_resolution: Option<String> = None;
        let mut latest_decision_bot_reply: Option<String> = None;
        let mut stop_rx = handle.stop_tx.subscribe();

        // Phase 1: Initial responders (skipped while resuming an in-flight handoff)
        while state.active_handoffs.is_empty() && state.active_handoff.is_none() {
            match *stop_rx.borrow() {
                StopSignal::ServerShutdown => return,
                StopSignal::UserCancelled => {
                    self.finish_cancelled_thread_run(handle, &mut thread, &[]);
                    return;
                }
                StopSignal::Running => {}
            }
            if state.pending_responders.is_empty() {
                break;
            }

            if state.is_main_thread {
                let wave_bots = pop_responder_wave(&mut state, &all_bots, MAX_PARALLEL_AGENTS);
                if wave_bots.is_empty() {
                    state.active_responder_bot_ids.clear();
                    state.active_responder_bot_id = None;
                    self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                    continue;
                }

                state.active_responder_bot_ids = wave_bots.iter().map(|b| b.id.clone()).collect();
                state.active_responder_bot_id = None;
                let mut active_working: Vec<WorkingBot> = wave_bots
                    .iter()
                    .map(|b| working_bot_from_bot(b, None))
                    .collect();
                self.checkpoint_thread_state(
                    &handle.run_id,
                    &state,
                    wave_bots.first().map(|b| b.id.as_str()),
                    wave_bots.first().map(|b| b.name.as_str()),
                    None,
                    "",
                );
                self.emit_wave_start(handle, &thread.id, &active_working, &wave_bots)
                    .await;
                self.update_and_broadcast_workflow_tasks(handle, &mut thread, |wf| {
                    let stage = wf.stage.clone();
                    for bot in &wave_bots {
                        orchestrator::advance_workflow_tasks_for_turn(
                            &mut wf.tasks,
                            bot,
                            &stage,
                            "start",
                        );
                    }
                });

                let history_snap = self.build_thread_history_snapshot(
                    &thread.id,
                    &state.run_started_at,
                    &state.turn_transcript,
                );
                let thread_snap = thread.clone();
                let settings_snap = settings.clone();
                let resume_note_snap = state.resume_note.clone();

                let mut join_set = JoinSet::new();
                for responder in wave_bots {
                    let db = self.db.clone();
                    let h = Arc::clone(handle);
                    let thr = thread_snap.clone();
                    let hist = history_snap.clone();
                    let sett = settings_snap.clone();
                    let rnote = resume_note_snap.clone();
                    let root_id = root_thread_id.clone();
                    let mut task_stop_rx = handle.stop_tx.subscribe();
                    join_set.spawn(async move {
                        let collected = stream_thread_reply_collect(
                            &db,
                            &h,
                            &responder,
                            &thr,
                            hist,
                            &sett,
                            rnote.as_deref(),
                            &root_id,
                            &mut task_stop_rx,
                            false,
                        )
                        .await;
                        let full_text = if !collected.had_error
                            && matches!(collected.stop_reason, StreamStopReason::Completed)
                        {
                            orchestrator::strip_acp_activity_markers(&collected.full_text)
                        } else {
                            collected.full_text
                        };
                        (
                            responder,
                            full_text,
                            collected.tool_art_ids,
                            collected.had_error,
                            collected.stop_reason,
                        )
                    });
                }

                while let Some(joined) = join_set.join_next().await {
                    let Ok((responder, full_text, tool_art_ids, had_error, stop_reason)) = joined
                    else {
                        continue;
                    };
                    match stop_reason {
                        StreamStopReason::ServerShutdown => {
                            join_set.abort_all();
                            let first_bot = state
                                .active_responder_bot_ids
                                .first()
                                .and_then(|id| all_bots.iter().find(|b| &b.id == id));
                            self.checkpoint_thread_state(
                                &handle.run_id,
                                &state,
                                first_bot.map(|b| b.id.as_str()),
                                first_bot.map(|b| b.name.as_str()),
                                None,
                                &full_text,
                            );
                            return;
                        }
                        StreamStopReason::UserCancelled => {
                            join_set.abort_all();
                            self.finish_cancelled_thread_run(handle, &mut thread, &[]);
                            return;
                        }
                        StreamStopReason::Completed => {}
                    }

                    state.active_responder_bot_ids.retain(|id| id != &responder.id);
                    active_working.retain(|w| w.id != responder.id);
                    self.emit_remaining_working(handle, &thread.id, &active_working, &all_bots)
                        .await;

                    if !had_error {
                        self.process_main_thread_responder_output(
                            handle,
                            &mut thread,
                            &all_bots,
                            &root_thread_id,
                            &mut state,
                            &responder,
                            &full_text,
                            &tool_art_ids,
                        );
                    } else {
                        self.update_and_broadcast_workflow_tasks(handle, &mut thread, |wf| {
                            let stage = wf.stage.clone();
                            orchestrator::advance_workflow_tasks_for_turn(
                                &mut wf.tasks,
                                &responder,
                                &stage,
                                "failed",
                            );
                        });
                    }

                    self.checkpoint_thread_state(
                        &handle.run_id,
                        &state,
                        active_working.first().map(|w| w.id.as_str()),
                        active_working.first().map(|w| w.name.as_str()),
                        None,
                        "",
                    );

                    match *stop_rx.borrow() {
                        StopSignal::ServerShutdown => {
                            join_set.abort_all();
                            let first_bot = state
                                .active_responder_bot_ids
                                .first()
                                .and_then(|id| all_bots.iter().find(|b| &b.id == id));
                            self.checkpoint_thread_state(
                                &handle.run_id,
                                &state,
                                first_bot.map(|b| b.id.as_str()),
                                first_bot.map(|b| b.name.as_str()),
                                None,
                                "",
                            );
                            return;
                        }
                        StopSignal::UserCancelled => {
                            join_set.abort_all();
                            self.finish_cancelled_thread_run(handle, &mut thread, &[]);
                            return;
                        }
                        StopSignal::Running => {}
                    }
                }

                state.active_responder_bot_ids.clear();
                state.active_responder_bot_id = None;
                state.resume_note = None;
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            }

            // Non-main threads (side threads / decision sub-chats): stream live BotDelta sequentially
            let Some(responder_id) = state.pending_responders.front().cloned() else {
                break;
            };
            let Some(responder) = all_bots.iter().find(|b| b.id == responder_id).cloned() else {
                state.pending_responders.pop_front();
                state.active_responder_bot_id = None;
                state.active_responder_bot_ids.clear();
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            };

            state.active_responder_bot_id = Some(responder.id.clone());
            state.active_responder_bot_ids = vec![responder.id.clone()];
            self.checkpoint_thread_state(
                &handle.run_id,
                &state,
                Some(&responder.id),
                Some(&responder.name),
                None,
                "",
            );

            let working = working_bot_from_bot(&responder, None);
            self.emit_wave_start(handle, &thread.id, &[working], &[responder.clone()])
                .await;

            let history = self.build_thread_history_snapshot(
                &thread.id,
                &state.run_started_at,
                &state.turn_transcript,
            );
            let collected = stream_thread_reply_collect(
                &self.db,
                handle,
                &responder,
                &thread,
                history,
                &settings,
                state.resume_note.as_deref(),
                &root_thread_id,
                &mut stop_rx,
                true,
            )
            .await;

            match collected.stop_reason {
                StreamStopReason::ServerShutdown => {
                    self.checkpoint_thread_state(
                        &handle.run_id,
                        &state,
                        Some(&responder.id),
                        Some(&responder.name),
                        None,
                        &collected.full_text,
                    );
                    return;
                }
                StreamStopReason::UserCancelled => {
                    self.finish_cancelled_thread_run(handle, &mut thread, &[]);
                    return;
                }
                StreamStopReason::Completed => {}
            }

            if !collected.had_error {
                let (stripped_content, artifact_blocks) =
                    artifacts::parse_artifact_blocks(&collected.full_text);
                let clean_prose = orchestrator::strip_acp_activity_markers(&stripped_content);
                let (visible_prose, explicit_outcome) =
                    orchestrator::parse_implementation_outcome(&clean_prose);
                if explicit_outcome.is_some() {
                    integrations::evict_acp_sessions_by_scope_prefix(&format!(
                        "thread:{}:",
                        thread.id
                    ))
                    .await;
                }
                let (visible_prose, turn_decision_resolution) =
                    orchestrator::parse_decision_resolution(&visible_prose);
                let final_content = if visible_prose.trim().is_empty() {
                    if let Some(ref res_text) = turn_decision_resolution {
                        res_text.clone()
                    } else if let Some(ref outcome_text) = explicit_outcome {
                        outcome_text.clone()
                    } else if !artifact_blocks.is_empty() {
                        "Opened in Viewer.".to_string()
                    } else {
                        "Done.".to_string()
                    }
                } else {
                    visible_prose
                };
                let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, &all_bots);
                let tool_art_ids = collected.tool_art_ids;
                let mut all_art_ids = tool_art_ids.clone();
                let sig = orchestrator::extract_status_summary(&final_content, &responder.name);
                let mut created_open_decision = false;

                if let Ok(mut bot_msg) = self.db.insert_thread_message(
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
                    let mut attached = self
                        .db
                        .attach_artifacts_to_message(&tool_art_ids, &bot_msg.id)
                        .unwrap_or_default();
                    if !artifact_blocks.is_empty() {
                        let persisted = artifacts::persist_parsed_artifact_blocks(
                            &self.db,
                            "thread",
                            Some(&root_thread_id),
                            Some(&bot_msg.id),
                            Some(&responder.id),
                            &artifact_blocks,
                        );
                        for (art, auto_open) in persisted {
                            all_art_ids.push(art.id.clone());
                            attached.push(art.clone());
                            let _ = handle.tx.send(RunEvent::Thread(
                                ThreadStreamEvent::ArtifactCreated {
                                    artifact: art,
                                    auto_open,
                                },
                            ));
                        }
                    }
                    bot_msg.artifacts = attached;
                    *state.reply_counts.entry(responder.id.clone()).or_insert(0) += 1;
                    thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                    let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                        message: bot_msg.clone(),
                        thread: thread.clone(),
                    }));

                    if thread.decision_id.is_none() {
                        if let Ok(extracted) = self.db.ensure_decisions_for_message(
                            &thread.id,
                            &bot_msg.id,
                            &final_content,
                            current_side_thread_id.as_deref(),
                        ) {
                            if !extracted.is_empty() {
                                created_open_decision = true;
                                if let Ok(all_decisions) =
                                    self.db.list_thread_decisions(&root_thread_id, None)
                                {
                                    let _ = handle.tx.send(RunEvent::Thread(
                                        ThreadStreamEvent::DecisionsUpdated {
                                            thread_id: root_thread_id.clone(),
                                            decisions: all_decisions,
                                        },
                                    ));
                                }
                            }
                        }
                    }

                    enqueue_handoffs(
                        &responder,
                        &bot_msg.id,
                        &final_content,
                        &reply_mentions,
                        0,
                        &thread,
                        &all_bots,
                        &mut state,
                    );
                }

                if thread.decision_id.is_some() {
                    if let Some(res) = turn_decision_resolution {
                        explicit_decision_resolution = Some(res);
                    }
                    if !final_content.trim().is_empty() {
                        latest_decision_bot_reply = Some(final_content.clone());
                    }
                } else if !state.is_main_thread {
                    subchat_candidates.push(SubchatOutcomeCandidate {
                        responder: responder.clone(),
                        raw_full_text: collected.full_text,
                        final_content,
                        explicit_outcome,
                        all_art_ids,
                        is_blocked: sig.status == "blocked"
                            || sig.status == "failed"
                            || created_open_decision,
                    });
                }
            }

            state.pending_responders.pop_front();
            state.active_responder_bot_id = None;
            state.active_responder_bot_ids.clear();
            state.resume_note = None;
            self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
        }

        // Phase 2: Bounded parallel handoff waves
        let mut had_handoff_work = false;
        let mut had_blocked_handoff = false;
        let mut last_outcome: Option<HandoffOutcomeInfo> = None;

        loop {
            match *stop_rx.borrow() {
                StopSignal::ServerShutdown => return,
                StopSignal::UserCancelled => {
                    let cancel_ids = collect_pickup_ids(&state);
                    self.finish_cancelled_thread_run(handle, &mut thread, &cancel_ids);
                    return;
                }
                StopSignal::Running => {}
            }

            let wave = select_parallel_handoff_wave(&mut state, &all_bots, MAX_PARALLEL_AGENTS);
            if wave.is_empty() {
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                break;
            }

            let mut prepared_wave: Vec<PreparedHandoffItem> = Vec::with_capacity(wave.len());
            for mut item in wave {
                let pickup_msg = if let Some(ref existing_id) = item.task.pickup_message_id {
                    self.db.get_thread_message(existing_id).ok().flatten()
                } else {
                    let pickup_meta = json!({
                        "kind": "handoff_pickup",
                        "status": "in_progress",
                        "from_bot_id": item.from_bot.id,
                        "from_bot_name": item.from_bot.name,
                        "from_bot_shape": item.from_bot.shape,
                        "from_bot_color": item.from_bot.color,
                        "to_bot_id": item.responder.id,
                        "to_bot_name": item.responder.name,
                        "to_bot_shape": item.responder.shape,
                        "to_bot_color": item.responder.color,
                        "source_message_id": item.task.source_message_id,
                        "source_thread_id": thread.id,
                        "source_thread_slug": thread.slug,
                        "task_summary": item.task.task_summary,
                    });
                    let pickup_content = format!(
                        "Picking this up from @{} — {}",
                        item.from_bot.name, item.task.task_summary
                    );
                    match self.db.insert_thread_message(
                        &thread.id,
                        "bot",
                        Some(item.responder.id.clone()),
                        &item.responder.name,
                        Some(item.responder.shape.clone()),
                        Some(item.responder.color.clone()),
                        item.responder.provider.clone(),
                        &pickup_content,
                        Some(item.task.source_message_id.clone()),
                        vec![],
                        vec![],
                        Some(pickup_meta),
                        false,
                    ) {
                        Ok(m) => {
                            item.task.pickup_message_id = Some(m.id.clone());
                            thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                                message: m.clone(),
                                thread: thread.clone(),
                            }));
                            Some(m)
                        }
                        Err(_) => None,
                    }
                };
                prepared_wave.push(PreparedHandoffItem {
                    task: item.task,
                    responder: item.responder,
                    pickup_msg,
                });
            }

            state.active_handoffs = prepared_wave.iter().map(|w| w.task.clone()).collect();
            state.active_handoff = None;
            let mut active_working: Vec<WorkingBot> = prepared_wave
                .iter()
                .map(|w| {
                    let activity = (!w.task.task_summary.trim().is_empty())
                        .then(|| w.task.task_summary.clone());
                    working_bot_from_bot(&w.responder, activity)
                })
                .collect();

            let first_task = state.active_handoffs.first();
            let first_act = first_task.and_then(|t| {
                (!t.task_summary.trim().is_empty()).then_some(t.task_summary.as_str())
            });
            self.checkpoint_thread_state(
                &handle.run_id,
                &state,
                prepared_wave.first().map(|w| w.responder.id.as_str()),
                prepared_wave.first().map(|w| w.responder.name.as_str()),
                first_act,
                "",
            );

            match *stop_rx.borrow() {
                StopSignal::ServerShutdown => return,
                StopSignal::UserCancelled => {
                    let cancel_ids = collect_pickup_ids(&state);
                    self.finish_cancelled_thread_run(handle, &mut thread, &cancel_ids);
                    return;
                }
                StopSignal::Running => {}
            }

            let wave_bots: Vec<Bot> = prepared_wave.iter().map(|w| w.responder.clone()).collect();
            self.emit_wave_start(handle, &thread.id, &active_working, &wave_bots)
                .await;
            if state.is_main_thread {
                self.update_and_broadcast_workflow_tasks(handle, &mut thread, |wf| {
                    let stage = wf.stage.clone();
                    for bot in &wave_bots {
                        orchestrator::advance_workflow_tasks_for_turn(
                            &mut wf.tasks,
                            bot,
                            &stage,
                            "start",
                        );
                    }
                });
            }

            let history_snap = self.build_thread_history_snapshot(
                &thread.id,
                &state.run_started_at,
                &state.turn_transcript,
            );
            let thread_snap = thread.clone();
            let settings_snap = settings.clone();
            let resume_note_snap = state.resume_note.clone();

            let mut join_set = JoinSet::new();
            for item in prepared_wave {
                let db = self.db.clone();
                let h = Arc::clone(handle);
                let thr = thread_snap.clone();
                let hist = history_snap.clone();
                let sett = settings_snap.clone();
                let rnote = resume_note_snap.clone();
                let root_id = root_thread_id.clone();
                let mut task_stop_rx = handle.stop_tx.subscribe();
                join_set.spawn(async move {
                    let collected = stream_thread_reply_collect(
                        &db,
                        &h,
                        &item.responder,
                        &thr,
                        hist,
                        &sett,
                        rnote.as_deref(),
                        &root_id,
                        &mut task_stop_rx,
                        false,
                    )
                    .await;
                    let (clean_prose, task_updates, artifact_blocks) = if !collected.had_error
                        && matches!(collected.stop_reason, StreamStopReason::Completed)
                    {
                        let (stripped_content, blocks) =
                            artifacts::parse_artifact_blocks(&collected.full_text);
                        let without_acp =
                            orchestrator::strip_acp_activity_markers(&stripped_content);
                        let (without_updates, parsed_updates) =
                            orchestrator::parse_task_updates(&without_acp);
                        let clean = orchestrator::strip_workflow_blocks(&without_updates);
                        (clean, parsed_updates, blocks)
                    } else {
                        (String::new(), None, Vec::new())
                    };
                    ParallelHandoffOutput {
                        item,
                        full_text: collected.full_text,
                        clean_prose,
                        task_updates,
                        artifact_blocks,
                        tool_art_ids: collected.tool_art_ids,
                        had_error: collected.had_error,
                        stop_reason: collected.stop_reason,
                    }
                });
            }

            while let Some(joined) = join_set.join_next().await {
                let Ok(out) = joined else {
                    continue;
                };
                match out.stop_reason {
                    StreamStopReason::ServerShutdown => {
                        join_set.abort_all();
                        let first_task = state.active_handoffs.first();
                        let first_bot = first_task
                            .and_then(|t| all_bots.iter().find(|b| b.id == t.to_bot_id));
                        let act = first_task.and_then(|t| {
                            (!t.task_summary.trim().is_empty()).then_some(t.task_summary.as_str())
                        });
                        self.checkpoint_thread_state(
                            &handle.run_id,
                            &state,
                            first_bot.map(|b| b.id.as_str()),
                            first_bot.map(|b| b.name.as_str()),
                            act,
                            &out.full_text,
                        );
                        return;
                    }
                    StreamStopReason::UserCancelled => {
                        join_set.abort_all();
                        let cancel_ids = collect_pickup_ids(&state);
                        self.finish_cancelled_thread_run(handle, &mut thread, &cancel_ids);
                        return;
                    }
                    StreamStopReason::Completed => {}
                }

                let completed_task = out.item.task.clone();
                let completed_bot_id = out.item.responder.id.clone();
                state.active_handoffs.retain(|h| {
                    if completed_task.pickup_message_id.is_some()
                        && h.pickup_message_id == completed_task.pickup_message_id
                    {
                        return false;
                    }
                    !(h.to_bot_id == completed_task.to_bot_id
                        && h.source_message_id == completed_task.source_message_id
                        && h.hop == completed_task.hop)
                });
                active_working.retain(|w| w.id != completed_bot_id);
                self.emit_remaining_working(handle, &thread.id, &active_working, &all_bots)
                    .await;

                if out.had_error {
                    if state.is_main_thread {
                        self.update_and_broadcast_workflow_tasks(handle, &mut thread, |wf| {
                            let stage = wf.stage.clone();
                            orchestrator::advance_workflow_tasks_for_turn(
                                &mut wf.tasks,
                                &out.item.responder,
                                &stage,
                                "failed",
                            );
                        });
                    }
                    if let Some(ref pmsg) = out.item.pickup_msg {
                        if let Some(updated_pickup) =
                            mark_pickup_card_status(&self.db, &pmsg.id, "failed")
                        {
                            let _ = handle.tx.send(RunEvent::Thread(
                                ThreadStreamEvent::MessageUpdated {
                                    message: updated_pickup,
                                },
                            ));
                        }
                    }
                } else {
                    let outcome = self
                        .process_handoff_output(
                            handle,
                            &mut thread,
                            &all_bots,
                            &root_thread_id,
                            current_side_thread_id.as_deref(),
                            &mut state,
                            out,
                        )
                        .await;
                    had_handoff_work = true;
                    if outcome.is_blocked {
                        had_blocked_handoff = true;
                    }
                    if thread.decision_id.is_some() {
                        if let Some(res) = outcome.explicit_decision_resolution.clone() {
                            explicit_decision_resolution = Some(res);
                        }
                        if !outcome.final_content.trim().is_empty() {
                            latest_decision_bot_reply = Some(outcome.final_content.clone());
                        }
                    } else if !state.is_main_thread {
                        subchat_candidates.push(SubchatOutcomeCandidate {
                            responder: outcome.responder.clone(),
                            raw_full_text: outcome.raw_full_text.clone(),
                            final_content: outcome.final_content.clone(),
                            explicit_outcome: outcome.explicit_outcome.clone(),
                            all_art_ids: outcome.all_art_ids.clone(),
                            is_blocked: outcome.is_blocked,
                        });
                    }
                    let should_replace = match last_outcome.as_ref() {
                        None => true,
                        Some(prev) => {
                            let is_trivial =
                                orchestrator::is_trivial_status_text(&outcome.final_content);
                            if is_trivial && !orchestrator::is_trivial_status_text(&prev.final_content)
                            {
                                false
                            } else if outcome.responder.role == "chief_of_staff" {
                                true
                            } else if prev.responder.role == "chief_of_staff" {
                                false
                            } else {
                                true
                            }
                        }
                    };
                    if should_replace {
                        last_outcome = Some(outcome);
                    }
                }

                let next_task = state.active_handoffs.first();
                let next_act = next_task.and_then(|t| {
                    (!t.task_summary.trim().is_empty()).then_some(t.task_summary.as_str())
                });
                self.checkpoint_thread_state(
                    &handle.run_id,
                    &state,
                    active_working.first().map(|w| w.id.as_str()),
                    active_working.first().map(|w| w.name.as_str()),
                    next_act,
                    "",
                );

                match *stop_rx.borrow() {
                    StopSignal::ServerShutdown => {
                        join_set.abort_all();
                        let first_task = state.active_handoffs.first();
                        let first_bot = first_task
                            .and_then(|t| all_bots.iter().find(|b| b.id == t.to_bot_id));
                        let act = first_task.and_then(|t| {
                            (!t.task_summary.trim().is_empty()).then_some(t.task_summary.as_str())
                        });
                        self.checkpoint_thread_state(
                            &handle.run_id,
                            &state,
                            first_bot.map(|b| b.id.as_str()),
                            first_bot.map(|b| b.name.as_str()),
                            act,
                            "",
                        );
                        return;
                    }
                    StopSignal::UserCancelled => {
                        join_set.abort_all();
                        let cancel_ids = collect_pickup_ids(&state);
                        self.finish_cancelled_thread_run(handle, &mut thread, &cancel_ids);
                        return;
                    }
                    StopSignal::Running => {}
                }
            }

            state.active_handoffs.clear();
            state.active_handoff = None;
            state.resume_note = None;
            self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
        }

        thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
        if state.is_main_thread && had_handoff_work && !workflow_blocks_handoffs(&thread) {
            let blocked_on_decisions = had_blocked_handoff || thread.open_decision_count > 0;
            if !blocked_on_decisions {
                let mut should_sync_guide = false;
                if let Some(mut wf) = thread.workflow.clone() {
                    if wf.stage == "implementing" {
                        wf.stage = "done".to_string();
                        if let Some(done_bot) = last_outcome
                            .as_ref()
                            .map(|o| &o.responder)
                            .or_else(|| all_bots.first())
                        {
                            orchestrator::advance_workflow_tasks_for_turn(
                                &mut wf.tasks,
                                done_bot,
                                "done",
                                "completed",
                            );
                        } else {
                            for t in &mut wf.tasks {
                                if t.status != "failed" {
                                    t.status = "done".to_string();
                                }
                            }
                        }
                        wf.updated_at = Utc::now().to_rfc3339();
                        should_sync_guide = true;
                        if let Ok(Some(updated_thread)) =
                            self.db.update_thread_workflow(&thread.id, Some(&wf))
                        {
                            thread = updated_thread;
                            let _ = handle.tx.send(RunEvent::Thread(
                                ThreadStreamEvent::WorkflowUpdated {
                                    thread: thread.clone(),
                                },
                            ));
                        }
                    }
                }
                if let Some(out) = last_outcome {
                    let (body, summary) =
                        format_outcome_card_body(&out.final_content, &out.responder.name);
                    if let Ok(mut outcome_msg) = self.db.insert_thread_message(
                        &thread.id,
                        "bot",
                        Some(out.responder.id.clone()),
                        &out.responder.name,
                        Some(out.responder.shape.clone()),
                        Some(out.responder.color.clone()),
                        out.responder.provider.clone(),
                        &body,
                        None,
                        vec![],
                        vec![],
                        Some(json!({
                            "kind": "outcome_card",
                            "status": "completed",
                            "summary": summary
                        })),
                        true,
                    ) {
                        should_sync_guide = true;
                        if !out.all_art_ids.is_empty() {
                            let attached = self
                                .db
                                .attach_artifacts_to_message(&out.all_art_ids, &outcome_msg.id)
                                .unwrap_or_default();
                            outcome_msg.artifacts = attached;
                        }
                        thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                            message: outcome_msg,
                            thread: thread.clone(),
                        }));
                    }
                }
                if should_sync_guide {
                    trigger_background_guide_sync(self.db.clone(), thread.id.clone());
                }
            }
        } else if !state.is_main_thread
            && thread.decision_id.is_none()
            && root_thread_id != thread.id
        {
            if !had_blocked_handoff {
                if let Some(cand) =
                    select_promotable_subchat_outcome(&trigger_user_text, &subchat_candidates)
                {
                    let source_text = cand
                        .explicit_outcome
                        .as_deref()
                        .unwrap_or(&cand.final_content);
                    let (body, summary) =
                        format_outcome_card_body(source_text, &cand.responder.name);
                    self.post_subchat_outcome_to_parent(
                        handle,
                        &thread,
                        &root_thread_id,
                        &cand.responder,
                        &body,
                        &summary,
                        &cand.all_art_ids,
                    );
                }
            }
        } else if let Some(ref dec_id) = thread.decision_id {
            if !had_blocked_handoff {
                let detected_resolution = explicit_decision_resolution.or_else(|| {
                    latest_decision_bot_reply
                        .as_deref()
                        .and_then(|reply| {
                            orchestrator::detect_selected_decision_outcome(
                                &trigger_user_text,
                                reply,
                            )
                        })
                });
                if let Some(resolution) = detected_resolution {
                    if let Ok(Some(existing)) = self.db.get_decision(dec_id) {
                        if existing.status != "resolved" {
                            if let Ok(Some(updated_dec)) = self.db.update_decision(
                                dec_id,
                                UpdateDecisionReq {
                                    status: Some("resolved".to_string()),
                                    resolution: Some(resolution),
                                    ..Default::default()
                                },
                            ) {
                                let effects = apply_decision_resolved_side_effects(
                                    &self.db,
                                    &updated_dec,
                                    true,
                                );
                                if let Ok(all_decisions) =
                                    self.db.list_thread_decisions(&root_thread_id, None)
                                {
                                    let _ = handle.tx.send(RunEvent::Thread(
                                        ThreadStreamEvent::DecisionsUpdated {
                                            thread_id: root_thread_id.clone(),
                                            decisions: all_decisions,
                                        },
                                    ));
                                }
                                if let (Some(main_msg), Some(parent_thread)) =
                                    (effects.main_message, effects.parent_thread)
                                {
                                    let _ = handle.tx.send(RunEvent::Thread(
                                        ThreadStreamEvent::ParentOutcomePosted {
                                            message: main_msg,
                                            thread: parent_thread,
                                        },
                                    ));
                                }
                            }
                        }
                    }
                }
            }
        }

        let _ = self.db.finish_agent_run(&handle.run_id, "completed", None);
        thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
        let _ = handle
            .tx
            .send(RunEvent::Thread(ThreadStreamEvent::StreamComplete { thread }));
    }

    async fn execute_bot_run(&self, handle: Arc<ActiveRunHandle>, state: BotRunState) {
        self.execute_bot_run_inner(&handle, state).await;
        self.remove_active(&handle.scope_type, &handle.scope_id, &handle.run_id)
            .await;
    }

    async fn execute_bot_run_inner(&self, handle: &Arc<ActiveRunHandle>, state: BotRunState) {
        let Some(bot) = self.db.get_bot(&state.bot_id).ok().flatten() else {
            let _ = self
                .db
                .finish_agent_run(&handle.run_id, "cancelled", Some("Bot not found"));
            return;
        };
        let history = self.db.list_messages(&bot.id).unwrap_or_default();
        let skills = self.db.list_skills(&bot.id).unwrap_or_default();
        let settings = self.db.get_settings().unwrap_or_default();

        let workspace_ctx = build_bot_workspace_context(&self.db, &bot);
        let (extra_ctx, workspace_bots) = if state.is_chief {
            let bots = self.db.list_bots().unwrap_or_default();
            let threads = self.db.list_threads().unwrap_or_default();
            let chief_ctx = orchestrator::build_chief_of_staff_context(&bots, &threads);
            let combined = match workspace_ctx {
                Some(ws) => format!("{chief_ctx}\n\n{ws}"),
                None => chief_ctx,
            };
            (Some(combined), bots)
        } else {
            (workspace_ctx, Vec::new())
        };
        let extra_ctx = append_resume_note(extra_ctx, state.resume_note.as_deref());

        let mut stop_rx = handle.stop_tx.subscribe();
        match *stop_rx.borrow() {
            StopSignal::ServerShutdown => return,
            StopSignal::UserCancelled => {
                let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
                return;
            }
            StopSignal::Running => {}
        }

        let mut llm_rx = llm::stream_reply_with_context(
            bot.clone(),
            history,
            skills,
            settings.clone(),
            extra_ctx,
            Vec::new(),
            Some(self.db.clone()),
            None,
        );

        let mut full_text = String::new();
        let mut plan_filter = orchestrator::ThreadPlanStreamFilter::new();
        let mut art_filter = artifacts::ArtifactBlockStreamFilter::new();
        let mut last_partial_save = Instant::now();
        let mut stop_reason = StreamStopReason::Completed;

        loop {
            tokio::select! {
                biased;
                changed = stop_rx.changed() => {
                    if changed.is_ok() {
                        match *stop_rx.borrow() {
                            StopSignal::ServerShutdown => {
                                stop_reason = StreamStopReason::ServerShutdown;
                                break;
                            }
                            StopSignal::UserCancelled => {
                                stop_reason = StreamStopReason::UserCancelled;
                                break;
                            }
                            StopSignal::Running => {}
                        }
                    }
                }
                chunk = llm_rx.recv() => {
                    let Some(chunk) = chunk else { break; };
                    match chunk {
                        Ok(delta) => {
                            full_text.push_str(&delta);
                            if last_partial_save.elapsed() >= PARTIAL_SAVE_INTERVAL {
                                let _ = self.db.update_agent_run_partial_output(&handle.run_id, &full_text);
                                last_partial_save = Instant::now();
                            }
                            let after_plan = if state.is_chief {
                                plan_filter.push(&delta)
                            } else {
                                delta
                            };
                            let visible = art_filter.push(&after_plan);
                            if !visible.is_empty() {
                                {
                                    let mut snap = handle.snapshot.write().await;
                                    snap.streaming_text.push_str(&visible);
                                    snap.updated_at = Utc::now().to_rfc3339();
                                }
                                let _ = handle.tx.send(RunEvent::Bot(StreamEvent::Delta { text: visible }));
                            }
                        }
                        Err(err) => {
                            let _ = self.db.finish_agent_run(&handle.run_id, "failed", Some(&err));
                            let _ = handle.tx.send(RunEvent::Bot(StreamEvent::Error { error: err }));
                            return;
                        }
                    }
                }
            }
        }

        match stop_reason {
            StreamStopReason::ServerShutdown => {
                drop(llm_rx);
                self.checkpoint_bot_state(
                    &handle.run_id,
                    &state,
                    Some(&bot.id),
                    Some(&bot.name),
                    &full_text,
                );
                return;
            }
            StreamStopReason::UserCancelled => {
                drop(llm_rx);
                let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
                return;
            }
            StreamStopReason::Completed => {}
        }

        let mut tail = String::new();
        if state.is_chief {
            let plan_tail = plan_filter.finish();
            if !plan_tail.is_empty() {
                tail.push_str(&art_filter.push(&plan_tail));
            }
        }
        tail.push_str(&art_filter.finish());
        if !tail.is_empty() {
            {
                let mut snap = handle.snapshot.write().await;
                snap.streaming_text.push_str(&tail);
            }
            let _ = handle.tx.send(RunEvent::Bot(StreamEvent::Delta { text: tail }));
        }

        let (raw_final_content, thread_ref) = if state.is_chief {
            let (content, tref, created_thread) = self
                .apply_chief_thread_plan(
                    &bot,
                    Some(state.user_msg_id.clone()),
                    &full_text,
                    &workspace_bots,
                )
                .await;
            if let Some(refreshed) = created_thread {
                let _ = handle.tx.send(RunEvent::Bot(StreamEvent::ThreadCreated {
                    thread: refreshed,
                }));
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

        match self.db.insert_message_with_thread_ref(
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
                let mut attached = Vec::new();
                if !artifact_blocks.is_empty() {
                    let persisted = artifacts::persist_parsed_artifact_blocks(
                        &self.db,
                        "bot",
                        Some(&bot.id),
                        Some(&assistant_msg.id),
                        Some(&bot.id),
                        &artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        attached.push(art.clone());
                        let _ = handle.tx.send(RunEvent::Bot(StreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }));
                    }
                }
                assistant_msg.artifacts = attached;
                let _ = self.db.finish_agent_run(&handle.run_id, "completed", None);
                if let Ok(Some(updated_bot)) = self.db.get_bot(&bot.id) {
                    let _ = handle.tx.send(RunEvent::Bot(StreamEvent::Done {
                        message: assistant_msg,
                        bot: updated_bot,
                    }));
                }
            }
            Err(e) => {
                let _ = self.db.finish_agent_run(&handle.run_id, "failed", Some(&e));
                let _ = handle.tx.send(RunEvent::Bot(StreamEvent::Error { error: e }));
            }
        }
    }

    pub(crate) async fn apply_chief_thread_plan(
        &self,
        bot: &Bot,
        origin_msg_id: Option<String>,
        full_text: &str,
        workspace_bots: &[Bot],
    ) -> (String, Option<ThreadRef>, Option<Thread>) {
        let mut thread_ref: Option<ThreadRef> = None;
        let mut created_for_event: Option<Thread> = None;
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
            if let Ok(created_thread) = self.db.create_thread(create_req) {
                let goal_text = if plan.topic.trim().is_empty() {
                    plan.title.clone()
                } else {
                    plan.topic.trim().to_string()
                };
                let synthetic_assessment = orchestrator::GoalAssessment {
                    thread_title: Some(created_thread.title.clone()),
                    goal: goal_text.clone(),
                    context_summary: plan.kickoff.trim().to_string(),
                    difficulty: "moderate".to_string(),
                    risk: "low".to_string(),
                    needs_grill: false,
                    rationale: "Kicked off from Chief of Staff thread plan.".to_string(),
                    recommended_team: None,
                    recommended_agents: plan.participants.clone(),
                    grill_questions: Vec::new(),
                    tasks: Vec::new(),
                };
                let initial_tasks = orchestrator::build_workflow_tasks_from_assessment(
                    &synthetic_assessment,
                    &workspace_bots,
                );
                let wf = ThreadWorkflow {
                    stage: "implementing".to_string(),
                    goal: goal_text,
                    context_summary: plan.kickoff.trim().to_string(),
                    difficulty: "moderate".to_string(),
                    risk: "low".to_string(),
                    needs_grill: false,
                    rationale: "Kicked off from Chief of Staff thread plan.".to_string(),
                    recommended_bot_ids: participant_ids.clone(),
                    recommended_bot_names: participant_ids
                        .iter()
                        .filter_map(|pid| {
                            workspace_bots
                                .iter()
                                .find(|b| &b.id == pid)
                                .map(|b| b.name.clone())
                        })
                        .collect(),
                    team_applied: true,
                    auto_thread_title: Some(created_thread.title.clone()),
                    tasks: initial_tasks,
                    updated_at: Utc::now().to_rfc3339(),
                    ..Default::default()
                };
                let _ = self.db.update_thread_workflow(&created_thread.id, Some(&wf));

                let sys_text = if created_thread.topic.is_empty() {
                    format!("{} started #{}", bot.name, created_thread.slug)
                } else {
                    format!(
                        "{} started #{} — {}",
                        bot.name, created_thread.slug, created_thread.topic
                    )
                };
                let _ = self.db.insert_thread_message(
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
                let _ = self.db.insert_thread_message(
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

                let refreshed = self
                    .db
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

                let raw_trigger_ids = if kickoff_mentions.is_empty() {
                    participant_ids
                } else {
                    kickoff_mentions
                };
                let has_lead_trigger = raw_trigger_ids.iter().any(|id| {
                    workspace_bots
                        .iter()
                        .any(|b| &b.id == id && llm::is_tech_lead_bot(b))
                });
                let trigger_ids: Vec<String> = if has_lead_trigger {
                    raw_trigger_ids
                        .into_iter()
                        .filter(|id| {
                            !workspace_bots
                                .iter()
                                .any(|b| &b.id == id && llm::is_builder_bot(b))
                        })
                        .collect()
                } else {
                    raw_trigger_ids
                };
                self.start_kickoff_thread_run(refreshed.clone(), trigger_ids)
                    .await;
                created_for_event = Some(refreshed);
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
        (final_content, thread_ref, created_for_event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prepare_resumed_state_preserves_handoff_pickup_and_transcript() {
        let mut pending = VecDeque::new();
        pending.push_back("bot-builder".to_string());
        let mut queue = VecDeque::new();
        queue.push_back(PersistedHandoffTask {
            from_bot_id: "bot-builder".into(),
            source_message_id: "msg-src-2".into(),
            to_bot_id: "bot-qa-reviewer".into(),
            task_summary: "Verify diff".into(),
            hop: 2,
            pickup_message_id: None,
        });
        let mut counts = HashMap::new();
        counts.insert("bot-tech-lead".to_string(), 1u8);

        let transcript = vec![ThreadMessage {
            id: "mem-1".into(),
            thread_id: "thr-1".into(),
            sender_type: "bot".into(),
            sender_bot_id: Some("bot-tech-lead".into()),
            sender_name: "Tech Lead".into(),
            sender_shape: None,
            sender_color: None,
            sender_provider: None,
            content: "Full technical plan details".into(),
            reply_to_id: None,
            mentions: vec![],
            attachments: vec![],
            reactions: vec![],
            metadata: None,
            request_id: String::new(),
            created_at: "2026-01-01T00:00:00Z".into(),
            side_thread_id: None,
            side_thread_reply_count: 0,
            decision_count: 0,
            open_decision_count: 0,
            artifacts: vec![],
        }];

        // Case 1: Active handoff preserves pickup_message_id & transcript
        let handoff_state = RunCheckpointState::Thread(ThreadRunState {
            thread_id: "thr-1".into(),
            user_msg_id: "msg-user".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: queue.clone(),
            active_handoff: Some(PersistedHandoffTask {
                from_bot_id: "bot-tech-lead".into(),
                source_message_id: "msg-src-1".into(),
                to_bot_id: "bot-builder".into(),
                task_summary: "Implement persistence — ✅".into(),
                hop: 1,
                pickup_message_id: Some("msg-pickup-1".into()),
            }),
            active_handoffs: vec![],
            reply_counts: counts.clone(),
            queued_bot_ids: HashSet::from(["bot-qa-reviewer".to_string()]),
            turn_transcript: transcript.clone(),
            resume_note: None,
            run_started_at: String::new(),
        });

        let rec = AgentRunRecord {
            id: "run-1".into(),
            scope_type: "thread".into(),
            scope_id: "thr-1".into(),
            status: "running".into(),
            trigger_message_id: Some("msg-user".into()),
            state_json: serde_json::to_string(&handoff_state).unwrap(),
            active_bot_id: Some("bot-builder".into()),
            active_bot_name: Some("Builder".into()),
            active_activity: Some("Implement persistence".into()),
            partial_output: format!("{}—partial chunk", "x".repeat(2000)),
            attempt_count: 1,
            last_error: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:01Z".into(),
            completed_at: None,
        };

        let resumed = prepare_resumed_run_state(&rec, 2).unwrap();
        let RunCheckpointState::Thread(st) = resumed else {
            panic!("Expected thread checkpoint");
        };
        assert_eq!(st.active_handoff, None);
        assert!(st.active_handoffs.is_empty());
        assert_eq!(st.handoff_queue.len(), 2);
        assert_eq!(
            st.handoff_queue
                .front()
                .and_then(|h| h.pickup_message_id.as_deref()),
            Some("msg-pickup-1")
        );
        assert_eq!(st.turn_transcript.len(), 1);
        let note = st.resume_note.unwrap();
        assert!(note.contains("attempt 2"));
        assert!(note.contains("—partial chunk"));

        // Case 2: Active responder re-queued at front without duplication
        let resp_state = RunCheckpointState::Thread(ThreadRunState {
            thread_id: "thr-1".into(),
            user_msg_id: "msg-user".into(),
            is_main_thread: false,
            pending_responders: pending,
            active_responder_bot_id: Some("bot-tech-lead".into()),
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        });
        let rec2 = AgentRunRecord {
            state_json: serde_json::to_string(&resp_state).unwrap(),
            ..rec
        };
        let RunCheckpointState::Thread(st2) = prepare_resumed_run_state(&rec2, 1).unwrap() else {
            panic!("Expected thread checkpoint");
        };
        assert_eq!(st2.active_responder_bot_id, None);
        assert_eq!(
            st2.pending_responders.into_iter().collect::<Vec<_>>(),
            vec!["bot-tech-lead".to_string(), "bot-builder".to_string()]
        );
    }

    #[tokio::test]
    async fn test_resume_respects_max_attempts_and_marks_pickup_failed() {
        let db = Database::open_in_memory().unwrap();
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Recovery Cap".into(),
                slug: Some("recovery-cap".into()),
                topic: None,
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
        let pickup = db
            .insert_thread_message(
                &thread.id,
                "bot",
                Some("bot-builder".into()),
                "Builder",
                None,
                None,
                None,
                "Picking up...",
                None,
                vec![],
                vec![],
                Some(json!({ "kind": "handoff_pickup", "status": "in_progress" })),
                false,
            )
            .unwrap();

        let checkpoint = RunCheckpointState::Thread(ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: "msg-u".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: Some(PersistedHandoffTask {
                from_bot_id: "bot-tech-lead".into(),
                source_message_id: "msg-src".into(),
                to_bot_id: "bot-builder".into(),
                task_summary: "Work".into(),
                hop: 1,
                pickup_message_id: Some(pickup.id.clone()),
            }),
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        });
        let run = db
            .create_agent_run(
                "thread",
                &thread.id,
                Some("msg-u"),
                &serde_json::to_string(&checkpoint).unwrap(),
            )
            .unwrap();
        for _ in 0..MAX_RESUME_ATTEMPTS {
            db.increment_agent_run_attempt(&run.id).unwrap();
        }

        let rm = RunManager::new(db.clone());
        let resumed = rm.resume_interrupted_runs().await;
        assert_eq!(resumed, 0);

        let after_run = db.get_agent_run(&run.id).unwrap().unwrap();
        assert_eq!(after_run.status, "failed");
        let after_pickup = db.get_thread_message(&pickup.id).unwrap().unwrap();
        assert_eq!(
            after_pickup.metadata.unwrap().get("status").and_then(|v| v.as_str()),
            Some("failed")
        );
    }

    #[tokio::test]
    async fn test_cancel_vs_shutdown_persistence() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());

        // 1. Run paused by shutdown stays 'running' in DB
        let cp1 = RunCheckpointState::Bot(BotRunState {
            bot_id: "bot-builder".into(),
            user_msg_id: "m1".into(),
            is_chief: false,
            resume_note: None,
        });
        let h1 = rm
            .persist_and_register_run(
                "bot",
                "bot-builder",
                Some("m1"),
                &cp1,
                Some("bot-builder".into()),
                Some("Builder".into()),
                None,
                vec![],
                None,
                0,
            )
            .await
            .unwrap();
        rm.shutdown_for_restart().await;
        assert_eq!(*h1.stop_tx.borrow(), StopSignal::ServerShutdown);
        let row1 = db.get_agent_run(&h1.run_id).unwrap().unwrap();
        assert_eq!(row1.status, "running");

        // 2. Explicit cancel_scope marks DB row 'cancelled'
        assert!(rm.cancel_scope("bot", "bot-builder").await);
        assert_eq!(*h1.stop_tx.borrow(), StopSignal::UserCancelled);
        let row1_cancelled = db.get_agent_run(&h1.run_id).unwrap().unwrap();
        assert_eq!(row1_cancelled.status, "cancelled");
    }

    #[test]
    fn test_prepare_resumed_state_preserves_parallel_active_handoffs_and_responders() {
        let mut pending = VecDeque::new();
        pending.push_back("bot-researcher".to_string());
        pending.push_back("bot-builder".to_string());

        let mut queued_handoffs = VecDeque::new();
        queued_handoffs.push_back(PersistedHandoffTask {
            from_bot_id: "bot-tech-lead".into(),
            source_message_id: "msg-src-0".into(),
            to_bot_id: "bot-qa-reviewer".into(),
            task_summary: "Run QA sweep".into(),
            hop: 1,
            pickup_message_id: None,
        });

        let parallel_handoff_state = RunCheckpointState::Thread(ThreadRunState {
            thread_id: "thr-par".into(),
            user_msg_id: "msg-user".into(),
            is_main_thread: true,
            pending_responders: pending,
            active_responder_bot_id: Some("bot-qa-reviewer".into()),
            active_responder_bot_ids: vec![
                "bot-tech-lead".into(),
                "bot-researcher".into(),
            ],
            handoff_queue: queued_handoffs,
            active_handoff: Some(PersistedHandoffTask {
                from_bot_id: "bot-tech-lead".into(),
                source_message_id: "msg-src-3".into(),
                to_bot_id: "bot-docs".into(),
                task_summary: "Update docs".into(),
                hop: 1,
                pickup_message_id: Some("pickup-legacy".into()),
            }),
            active_handoffs: vec![
                PersistedHandoffTask {
                    from_bot_id: "bot-tech-lead".into(),
                    source_message_id: "msg-src-1".into(),
                    to_bot_id: "bot-builder".into(),
                    task_summary: "Build API".into(),
                    hop: 1,
                    pickup_message_id: Some("pickup-1".into()),
                },
                PersistedHandoffTask {
                    from_bot_id: "bot-tech-lead".into(),
                    source_message_id: "msg-src-2".into(),
                    to_bot_id: "bot-researcher".into(),
                    task_summary: "Check schema".into(),
                    hop: 1,
                    pickup_message_id: Some("pickup-2".into()),
                },
            ],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::from(["bot-qa-reviewer".to_string()]),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        });

        let rec = AgentRunRecord {
            id: "run-par".into(),
            scope_type: "thread".into(),
            scope_id: "thr-par".into(),
            status: "running".into(),
            trigger_message_id: Some("msg-user".into()),
            state_json: serde_json::to_string(&parallel_handoff_state).unwrap(),
            active_bot_id: None,
            active_bot_name: None,
            active_activity: None,
            partial_output: String::new(),
            attempt_count: 1,
            last_error: None,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:01Z".into(),
            completed_at: None,
        };

        let RunCheckpointState::Thread(st) = prepare_resumed_run_state(&rec, 2).unwrap() else {
            panic!("Expected thread checkpoint");
        };

        assert!(st.active_handoffs.is_empty());
        assert_eq!(st.active_handoff, None);
        assert!(st.active_responder_bot_ids.is_empty());
        assert_eq!(st.active_responder_bot_id, None);

        let queue_bots_and_pickups: Vec<(&str, Option<&str>)> = st
            .handoff_queue
            .iter()
            .map(|h| (h.to_bot_id.as_str(), h.pickup_message_id.as_deref()))
            .collect();
        assert_eq!(
            queue_bots_and_pickups,
            vec![
                ("bot-builder", Some("pickup-1")),
                ("bot-researcher", Some("pickup-2")),
                ("bot-docs", Some("pickup-legacy")),
                ("bot-qa-reviewer", None),
            ]
        );
        assert!(st.queued_bot_ids.contains("bot-builder"));
        assert!(st.queued_bot_ids.contains("bot-researcher"));
        assert!(st.queued_bot_ids.contains("bot-docs"));
        assert!(st.queued_bot_ids.contains("bot-qa-reviewer"));

        let responders: Vec<&str> = st.pending_responders.iter().map(String::as_str).collect();
        assert_eq!(
            responders,
            vec![
                "bot-tech-lead",
                "bot-researcher",
                "bot-qa-reviewer",
                "bot-builder",
            ]
        );
    }

    #[test]
    fn test_select_parallel_handoff_wave_dedupes_and_caps() {
        let make_bot = |id: &str, name: &str, role: &str| Bot {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            description: String::new(),
            shape: "circle".into(),
            color: "#000".into(),
            system_prompt: String::new(),
            is_private: false,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: String::new(),
            voice_speed: String::new(),
            language: String::new(),
            computer_status: String::new(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            provider: None,
            model: None,
            working_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
        };

        let all_bots = vec![
            make_bot("bot-chief", "Chief", "chief_of_staff"),
            make_bot("bot-lead", "Tech Lead", "tech_lead"),
            make_bot("bot-1", "Builder", "builder"),
            make_bot("bot-2", "Researcher", "researcher"),
            make_bot("bot-3", "QA Reviewer", "qa"),
            make_bot("bot-4", "Designer", "designer"),
            make_bot("bot-5", "Writer", "writer"),
            make_bot("bot-6", "Maxed", "specialist"),
        ];

        let task = |to: &str, summary: &str, pickup: Option<&str>| PersistedHandoffTask {
            from_bot_id: "bot-lead".into(),
            source_message_id: "msg-src".into(),
            to_bot_id: to.into(),
            task_summary: summary.into(),
            hop: 1,
            pickup_message_id: pickup.map(str::to_string),
        };

        let mut state = ThreadRunState {
            thread_id: "thr-wave".into(),
            user_msg_id: "msg-u".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::from(vec![
                task("bot-missing", "Ghost", None),
                task("bot-chief", "Chief wrap-up", None),
                task("bot-6", "Already replied max times", None),
                task("bot-2", "Research 1", None),
                task("bot-2", "Research 2 (dup in same wave)", None),
                task("bot-3", "QA check", None),
                task("bot-4", "Design pass", None),
                task("bot-5", "Docs pass (exceeds cap 4)", None),
            ]),
            active_handoff: None,
            active_handoffs: vec![task("bot-1", "Resumed build", Some("pickup-1"))],
            reply_counts: HashMap::from([("bot-6".to_string(), 2u8)]),
            queued_bot_ids: HashSet::from([
                "bot-chief".into(),
                "bot-2".into(),
                "bot-3".into(),
                "bot-4".into(),
                "bot-5".into(),
                "bot-6".into(),
            ]),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };

        let wave = select_parallel_handoff_wave(&mut state, &all_bots, MAX_PARALLEL_AGENTS);
        let wave_ids: Vec<&str> = wave.iter().map(|w| w.responder.id.as_str()).collect();
        assert_eq!(wave_ids, vec!["bot-1", "bot-chief", "bot-2", "bot-3"]);
        assert_eq!(wave[0].task.pickup_message_id.as_deref(), Some("pickup-1"));
        assert!(state.active_handoffs.is_empty());

        let remaining: Vec<(&str, &str)> = state
            .handoff_queue
            .iter()
            .map(|t| (t.to_bot_id.as_str(), t.task_summary.as_str()))
            .collect();
        assert_eq!(
            remaining,
            vec![
                ("bot-2", "Research 2 (dup in same wave)"),
                ("bot-4", "Design pass"),
                ("bot-5", "Docs pass (exceeds cap 4)"),
            ]
        );
        assert!(state.queued_bot_ids.contains("bot-2"));
        assert!(state.queued_bot_ids.contains("bot-4"));
        assert!(state.queued_bot_ids.contains("bot-5"));
        assert!(!state.queued_bot_ids.contains("bot-chief"));
        assert!(!state.queued_bot_ids.contains("bot-3"));
    }

    #[test]
    fn test_enqueue_handoffs_orders_tech_lead_before_builder_and_allows_chief_wrapup() {
        let make_bot = |id: &str, name: &str, role: &str| Bot {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            description: String::new(),
            shape: "circle".into(),
            color: "#000".into(),
            system_prompt: String::new(),
            is_private: false,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: String::new(),
            voice_speed: String::new(),
            language: String::new(),
            computer_status: String::new(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            provider: None,
            model: None,
            working_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
        };

        let chief = make_bot("bot-chief-of-staff", "Chief of Staff", "chief_of_staff");
        let lead = make_bot("bot-tech-lead", "Tech Lead", "specialist");
        let builder = make_bot("bot-builder", "Builder", "specialist");
        let all_bots = vec![chief.clone(), lead.clone(), builder.clone()];

        let db = Database::open_in_memory().unwrap();
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Order Check".into(),
                slug: None,
                topic: None,
                participant_ids: vec![chief.id.clone(), lead.id.clone(), builder.id.clone()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: Some(chief.id.clone()),
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: None,
                acp_working_dir: None,
            })
            .unwrap();

        let mut state = ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: "u1".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::from([(chief.id.clone(), 1)]),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };

        // Chief mentioning both Tech Lead and Builder should only enqueue Tech Lead first
        enqueue_handoffs(
            &chief,
            "m1",
            "@Tech Lead plan this and guide @Builder",
            &[lead.id.clone(), builder.id.clone()],
            0,
            &thread,
            &all_bots,
            &mut state,
        );
        let queued: Vec<&str> = state
            .handoff_queue
            .iter()
            .map(|h| h.to_bot_id.as_str())
            .collect();
        assert_eq!(queued, vec!["bot-tech-lead"]);

        // Builder mentioning both Tech Lead and Chief of Staff should only enqueue Tech Lead first
        state.handoff_queue.clear();
        state.queued_bot_ids.clear();
        enqueue_handoffs(
            &builder,
            "m1b",
            "@Tech Lead done, please review and hand off to @Chief of Staff",
            &[lead.id.clone(), chief.id.clone()],
            1,
            &thread,
            &all_bots,
            &mut state,
        );
        let builder_review_queued: Vec<&str> = state
            .handoff_queue
            .iter()
            .map(|h| h.to_bot_id.as_str())
            .collect();
        assert_eq!(builder_review_queued, vec!["bot-tech-lead"]);

        // Tech Lead handing back to Chief of Staff (even after Chief already replied once) is allowed
        state.handoff_queue.clear();
        state.queued_bot_ids.clear();
        enqueue_handoffs(
            &lead,
            "m2",
            "@Chief of Staff everything is verified and complete.",
            &[chief.id.clone()],
            1,
            &thread,
            &all_bots,
            &mut state,
        );
        let wrapup_queued: Vec<&str> = state
            .handoff_queue
            .iter()
            .map(|h| h.to_bot_id.as_str())
            .collect();
        assert_eq!(wrapup_queued, vec!["bot-chief-of-staff"]);
    }

    #[test]
    fn test_build_thread_history_snapshot_keeps_prior_chatter_without_duplicating_current_run() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let thread = db
            .create_thread(CreateThreadReq {
                title: "History Continuity".into(),
                slug: None,
                topic: None,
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

        let prior_chatter = db
            .insert_thread_message(
                &thread.id,
                "bot",
                Some("bot-tech-lead".into()),
                "Tech Lead",
                None,
                None,
                None,
                "Prior run plan: edit orchestrator.rs",
                None,
                vec![],
                vec![],
                Some(json!({ "kind": "agent_chatter" })),
                false,
            )
            .unwrap();

        // Ensure run_started_at is strictly after prior_chatter.created_at
        let run_started_at = (Utc::now() + chrono::Duration::seconds(5)).to_rfc3339();
        let curr_turn = ThreadMessage {
            id: "mem-curr".into(),
            thread_id: thread.id.clone(),
            sender_type: "bot".into(),
            sender_bot_id: Some("bot-builder".into()),
            sender_name: "Builder".into(),
            sender_shape: None,
            sender_color: None,
            sender_provider: None,
            content: "Current run execution step".into(),
            reply_to_id: None,
            mentions: vec![],
            attachments: vec![],
            reactions: vec![],
            metadata: None,
            request_id: String::new(),
            created_at: run_started_at.clone(),
            side_thread_id: None,
            side_thread_reply_count: 0,
            decision_count: 0,
            open_decision_count: 0,
            artifacts: vec![],
        };

        let hist = rm.build_thread_history_snapshot(&thread.id, &run_started_at, &[curr_turn]);
        let contents: Vec<&str> = hist.iter().map(|m| m.content.as_str()).collect();
        assert!(contents.contains(&prior_chatter.content.as_str()));
        assert!(contents.contains(&"Current run execution step"));
        assert_eq!(
            hist.iter()
                .filter(|m| m.content == "Prior run plan: edit orchestrator.rs")
                .count(),
            1
        );
    }

    #[test]
    fn test_is_at_or_after_run_start_parses_rfc3339_offsets_and_falls_back() {
        let run_started = "2026-12-05T21:45:00+00:00";
        let run_dt = chrono::DateTime::parse_from_rfc3339(run_started).ok();

        // 'Z' is lexicographically greater than '+', so string compare gets this wrong.
        assert!(!is_at_or_after_run_start(
            "2026-12-05T21:44:59Z",
            run_started,
            run_dt
        ));
        assert!(is_at_or_after_run_start(
            "2026-12-05T21:45:00Z",
            run_started,
            run_dt
        ));
        // Timezone offset representing an earlier UTC instant (21:44:00Z)
        assert!(!is_at_or_after_run_start(
            "2026-12-05T22:44:00+01:00",
            run_started,
            run_dt
        ));
        // Empty run_started_at skips chatter safely
        assert!(is_at_or_after_run_start(
            "2026-12-05T21:44:59Z",
            "",
            None
        ));
        // Non-RFC3339 fallback
        assert!(!is_at_or_after_run_start(
            "2026-12-05 21:44:00",
            "2026-12-05 21:45:00",
            None
        ));
        assert!(is_at_or_after_run_start(
            "2026-12-05 21:45:00",
            "2026-12-05 21:45:00",
            None
        ));
    }

    #[tokio::test]
    async fn test_post_subchat_outcome_to_parent_for_side_thread_and_decision_subchat() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let bot = db.list_bots().unwrap().into_iter().next().unwrap();

        let main_thread = db
            .create_thread(CreateThreadReq {
                title: "Main Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![bot.id.clone()],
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

        let (side_thread, _) = db
            .create_or_get_side_thread(
                &main_thread.id,
                CreateSideThreadReq {
                    title: Some("Side Implementation".into()),
                    topic: Some("Patch parser".into()),
                    parent_message_id: None,
                    participant_ids: vec![],
                    initial_message: None,
                },
            )
            .unwrap();

        let decision = db
            .create_decision(
                &main_thread.id,
                CreateDecisionReq {
                    title: "Auth Mode".into(),
                    summary: "Pick auth mode".into(),
                    ..Default::default()
                },
            )
            .unwrap();
        let (_, dec_thread, _) = db.open_decision_sub_chat(&decision.id).unwrap().unwrap();

        let (tx, mut rx) = broadcast::channel(16);
        let (stop_tx, _) = watch::channel(StopSignal::Running);
        let handle = Arc::new(ActiveRunHandle {
            run_id: "run-test".into(),
            scope_type: "thread".into(),
            scope_id: side_thread.id.clone(),
            trigger_message_id: None,
            created_at: Utc::now().to_rfc3339(),
            tx,
            stop_tx,
            snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots: vec![],
                thinking_bot: None,
                streaming_text: String::new(),
                active_bot_id: None,
                active_bot_name: None,
                active_activity: None,
                attempt_count: 1,
                updated_at: Utc::now().to_rfc3339(),
            })),
        });

        let side_posted = rm
            .post_subchat_outcome_to_parent(
                &handle,
                &side_thread,
                &main_thread.id,
                &bot,
                "Implemented parser fix and verified tests.",
                "Implemented parser fix",
                &[],
            )
            .expect("Expected side-thread outcome message");
        assert_eq!(side_posted.thread_id, main_thread.id);
        let side_meta = side_posted.metadata.as_ref().unwrap();
        assert_eq!(side_meta["kind"], "outcome_card");
        assert_eq!(side_meta["source_kind"], "side_thread");
        assert_eq!(side_meta["side_thread_id"], side_thread.id);
        assert_eq!(side_meta["source_thread_title"], "Side Implementation");

        let dec_posted = rm.post_subchat_outcome_to_parent(
            &handle,
            &dec_thread,
            &main_thread.id,
            &bot,
            "Implemented JWT auth mode.",
            "Implemented JWT auth mode",
            &[],
        );
        assert!(
            dec_posted.is_none(),
            "Decision sub-threads must not auto-post raw chat as outcome_card into main thread"
        );

        let main_msgs = db.list_thread_messages(&main_thread.id).unwrap();
        assert_eq!(main_msgs.len(), 1);

        let ev1 = rx.try_recv().unwrap();
        assert!(matches!(
            ev1,
            RunEvent::Thread(ThreadStreamEvent::ParentOutcomePosted { .. })
        ));
        assert!(rx.try_recv().is_err());

        // Resolving the decision posts ONLY the concise `decision_resolved` outcome to main thread.
        let resolved = db
            .update_decision(
                &decision.id,
                UpdateDecisionReq {
                    status: Some("resolved".into()),
                    resolution: Some("Use JWT with PKCE.".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        let effects = apply_decision_resolved_side_effects(&db, &resolved, true);
        let outcome_msg = effects.main_message.expect("Expected decision_resolved message");
        assert_eq!(outcome_msg.thread_id, main_thread.id);
        let meta = outcome_msg.metadata.as_ref().unwrap();
        assert_eq!(meta["kind"], "decision_resolved");
        assert_eq!(meta["decision_id"], decision.id);
        assert_eq!(meta["resolution"], "Use JWT with PKCE.");
    }

    #[test]
    fn test_select_promotable_subchat_outcome_prefers_explicit_and_skips_waiting() {
        let db = Database::open_in_memory().unwrap();
        let bots = db.list_bots().unwrap();
        let cos = bots
            .iter()
            .find(|b| b.role == "chief_of_staff")
            .unwrap()
            .clone();
        let builder = bots
            .iter()
            .find(|b| b.id == "bot-builder")
            .unwrap()
            .clone();

        let candidates = vec![
            SubchatOutcomeCandidate {
                responder: builder.clone(),
                raw_full_text: "Built it.".into(),
                final_content: "Built release checklist.".into(),
                explicit_outcome: Some("- Check migrations\n- Verify health endpoint".into()),
                all_art_ids: vec![],
                is_blocked: false,
            },
            SubchatOutcomeCandidate {
                responder: cos.clone(),
                raw_full_text: "Both staged and ready. Please share the repo path.".into(),
                final_content: "Both staged and ready. Please share the repo path.".into(),
                explicit_outcome: None,
                all_art_ids: vec![],
                is_blocked: false,
            },
        ];

        // Even though Chief of Staff spoke last, its waiting message is rejected and Builder's
        // explicit implementation-outcome wins.
        let picked = select_promotable_subchat_outcome(
            "Agreed, go ahead and implement a 2-bullet checklist",
            &candidates,
        )
        .expect("Expected explicit outcome to be selected");
        assert_eq!(picked.responder.id, builder.id);

        // Non-implementation question with no fences/tools returns None
        let qa_only = vec![candidates[1].clone()];
        assert!(select_promotable_subchat_outcome(
            "What should we double check before release?",
            &qa_only,
        )
        .is_none());
    }

    #[test]
    fn test_goal_assessment_auto_updates_thread_title_slug_and_respects_manual_rename() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let all_bots = db.list_bots().unwrap();
        let chief = all_bots
            .iter()
            .find(|b| b.role == "chief_of_staff")
            .unwrap()
            .clone();

        let mut thread = db
            .create_thread(CreateThreadReq {
                title: "Quick Team Task".into(),
                slug: None,
                topic: None,
                participant_ids: vec![chief.id.clone(), "bot-tech-lead".into(), "bot-builder".into()],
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
        assert_eq!(thread.slug, "quick-team-task");
        assert!(thread.topic.is_empty());

        let (tx, mut rx) = broadcast::channel(32);
        let (stop_tx, _) = watch::channel(StopSignal::Running);
        let handle = Arc::new(ActiveRunHandle {
            run_id: "run-title-sync".into(),
            scope_type: "thread".into(),
            scope_id: thread.id.clone(),
            trigger_message_id: None,
            created_at: Utc::now().to_rfc3339(),
            tx,
            stop_tx,
            snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots: vec![],
                thinking_bot: None,
                streaming_text: String::new(),
                active_bot_id: None,
                active_bot_name: None,
                active_activity: None,
                attempt_count: 1,
                updated_at: Utc::now().to_rfc3339(),
            })),
        });

        let mut state = ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: "u1".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };

        // 1. Initial Goal definition updates title, slug, and empty topic, and broadcasts live SSE
        let initial_reply = r#"Scoping the focus timer task.
```goal-assessment
{
  "thread_title": "Focus Timer Widget",
  "goal": "Build an interactive 25:00 focus timer widget in Test Repo",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "recommended_agents": ["Tech Lead", "Builder"]
}
```"#;
        let root_id = thread.id.clone();
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            initial_reply,
            &[],
        );

        assert_eq!(thread.title, "Focus Timer Widget");
        assert_eq!(thread.slug, "focus-timer-widget");
        assert_eq!(
            thread.topic,
            "Build an interactive 25:00 focus timer widget in Test Repo"
        );
        let persisted = db.get_thread(&thread.id).unwrap().unwrap();
        assert_eq!(persisted.title, "Focus Timer Widget");
        assert_eq!(persisted.slug, "focus-timer-widget");

        let mut saw_workflow_updated = false;
        while let Ok(ev) = rx.try_recv() {
            if let RunEvent::Thread(ThreadStreamEvent::WorkflowUpdated { thread: ev_thr }) = ev {
                assert_eq!(ev_thr.title, "Focus Timer Widget");
                assert_eq!(ev_thr.slug, "focus-timer-widget");
                saw_workflow_updated = true;
            }
        }
        assert!(saw_workflow_updated, "expected WorkflowUpdated SSE with new title/slug");

        // 2. Subsequent Goal refinement updates title & slug when user has NOT manually renamed
        let refined_reply = r#"Refining goal to include Pomodoro cycles.
```goal-assessment
{
  "goal": "Build a Pomodoro cycle timer with audio chime in Test Repo",
  "difficulty": "moderate",
  "risk": "low",
  "needs_grill": true,
  "recommended_agents": ["Tech Lead", "Builder"]
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            refined_reply,
            &[],
        );
        assert_eq!(thread.title, "Pomodoro cycle timer with audio chime");
        assert_eq!(thread.slug, "pomodoro-cycle-timer-with-audio");
        assert_eq!(thread.workflow.as_ref().unwrap().goal_version, 2);

        // Drain channel
        while rx.try_recv().is_ok() {}

        // 3. Explicit manual rename updates slug too and is safeguarded on later refinements
        thread = db
            .update_thread(
                &thread.id,
                UpdateThreadReq {
                    title: Some("My Custom Timer Lab".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(thread.title, "My Custom Timer Lab");
        assert_eq!(thread.slug, "my-custom-timer-lab");

        let third_reply = r#"Expanding scope to team leaderboard.
```goal-assessment
{
  "thread_title": "Focus Leaderboard",
  "goal": "Add a team focus leaderboard with weekly streaks",
  "difficulty": "moderate",
  "risk": "medium",
  "needs_grill": true,
  "recommended_agents": ["Tech Lead", "Builder"]
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            third_reply,
            &[],
        );
        assert_eq!(thread.title, "My Custom Timer Lab");
        assert_eq!(thread.slug, "my-custom-timer-lab");
        assert_eq!(
            thread.workflow.as_ref().unwrap().goal,
            "Add a team focus leaderboard with weekly streaks"
        );
        let persisted_after = db.get_thread(&thread.id).unwrap().unwrap();
        assert_eq!(persisted_after.title, "My Custom Timer Lab");
        assert_eq!(persisted_after.slug, "my-custom-timer-lab");
    }

    #[test]
    fn test_goal_assessment_populates_and_updates_workflow_tasks_live() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let all_bots = db.list_bots().unwrap();
        let chief = all_bots
            .iter()
            .find(|b| b.id == "bot-chief-of-staff")
            .unwrap()
            .clone();
        let lead = all_bots
            .iter()
            .find(|b| b.id == "bot-tech-lead")
            .unwrap()
            .clone();

        let mut thread = db
            .create_thread(CreateThreadReq {
                title: "New Thread".into(),
                slug: None,
                topic: None,
                participant_ids: vec![chief.id.clone(), lead.id.clone()],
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

        let (tx, mut rx) = broadcast::channel(64);
        let (stop_tx, _stop_rx) = watch::channel(StopSignal::Running);
        let handle = Arc::new(ActiveRunHandle {
            run_id: "run-wf-tasks".into(),
            scope_type: "thread".into(),
            scope_id: thread.id.clone(),
            trigger_message_id: None,
            created_at: Utc::now().to_rfc3339(),
            tx,
            stop_tx,
            snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots: vec![],
                thinking_bot: None,
                streaming_text: String::new(),
                active_bot_id: None,
                active_bot_name: None,
                active_activity: None,
                attempt_count: 1,
                updated_at: Utc::now().to_rfc3339(),
            })),
        });
        let mut state = ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: "u1".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };
        let root_id = thread.id.clone();

        // 1. Initial GoalAssessment with explicit tasks populates workflow.tasks
        let initial_reply = r#"Scoping the export workflow.
```goal-assessment
{
  "thread_title": "CSV Audit Export",
  "goal": "Build CSV export for audit logs",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "recommended_agents": ["Tech Lead", "Builder", "QA Reviewer"],
  "tasks": [
    {"title": "Define CSV columns & streaming contract", "owner": "Tech Lead"},
    {"title": "Implement export endpoint & UI button", "owner": "Builder"},
    {"title": "Verify large dataset downloads", "owner": "QA Reviewer"}
  ]
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            initial_reply,
            &[],
        );

        let tasks = &thread.workflow.as_ref().unwrap().tasks;
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].title, "Define CSV columns & streaming contract");
        assert_eq!(tasks[0].owner_bot_id.as_deref(), Some("bot-tech-lead"));
        assert_eq!(tasks[0].status, "pending");

        // Drain channel
        while rx.try_recv().is_ok() {}

        // 2. Tech Lead turn with ```task-updates strips block and broadcasts live WorkflowUpdated
        let lead_reply = r#"Contract is finalized and ready for implementation.
```task-updates
[
  {"title": "Define CSV columns", "status": "done"},
  {"title": "Implement export endpoint", "status": "in_progress"}
]
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &lead,
            lead_reply,
            &[],
        );
        let updated_tasks = &thread.workflow.as_ref().unwrap().tasks;
        assert_eq!(updated_tasks[0].status, "done");
        assert_eq!(updated_tasks[1].status, "in_progress");
        assert_eq!(updated_tasks[2].status, "pending");

        let mut saw_wf_update = false;
        while let Ok(ev) = rx.try_recv() {
            if let RunEvent::Thread(ThreadStreamEvent::WorkflowUpdated { thread: ev_thr }) = ev {
                assert_eq!(ev_thr.workflow.as_ref().unwrap().tasks[0].status, "done");
                saw_wf_update = true;
            }
        }
        assert!(saw_wf_update, "expected WorkflowUpdated SSE after task-updates");

        // 3. Goal refinement without `tasks` preserves existing tasks and progress
        let refine_reply = r#"Tightening goal wording.
```goal-assessment
{
  "goal": "Build streaming CSV export for audit logs with date filters",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            refine_reply,
            &[],
        );
        let preserved = &thread.workflow.as_ref().unwrap().tasks;
        assert_eq!(preserved.len(), 3);
        assert_eq!(preserved[0].status, "done");
        assert_eq!(preserved[1].status, "in_progress");
    }

    #[test]
    fn test_tech_lead_plan_expands_coarse_tasks_into_concrete_logical_steps_and_broadcasts() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let all_bots = db.list_bots().unwrap();
        let chief = all_bots
            .iter()
            .find(|b| b.id == "bot-chief-of-staff")
            .unwrap()
            .clone();
        let lead = all_bots
            .iter()
            .find(|b| b.id == "bot-tech-lead")
            .unwrap()
            .clone();
        let builder = all_bots
            .iter()
            .find(|b| b.id == "bot-builder")
            .unwrap()
            .clone();
        let qa = all_bots
            .iter()
            .find(|b| b.id == "bot-qa-reviewer")
            .unwrap()
            .clone();

        let mut thread = db
            .create_thread(CreateThreadReq {
                title: "Focus Timer".into(),
                slug: None,
                topic: Some("Build focus timer".into()),
                participant_ids: vec![
                    chief.id.clone(),
                    lead.id.clone(),
                    builder.id.clone(),
                    qa.id.clone(),
                ],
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

        let (tx, mut rx) = broadcast::channel(64);
        let (stop_tx, _stop_rx) = watch::channel(StopSignal::Running);
        let handle = Arc::new(ActiveRunHandle {
            run_id: "run-plan-expand".into(),
            scope_type: "thread".into(),
            scope_id: thread.id.clone(),
            trigger_message_id: None,
            created_at: Utc::now().to_rfc3339(),
            tx,
            stop_tx,
            snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots: vec![],
                thinking_bot: None,
                streaming_text: String::new(),
                active_bot_id: None,
                active_bot_name: None,
                active_activity: None,
                attempt_count: 1,
                updated_at: Utc::now().to_rfc3339(),
            })),
        });
        let mut state = ThreadRunState {
            thread_id: thread.id.clone(),
            is_main_thread: true,
            user_msg_id: "user-msg-plan".into(),
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };
        let root_id = thread.id.clone();

        // 1. Chief of Staff creates coarse initial milestones (fallback synthesis)
        let intake_reply = r#"Looks clear and low risk. Routing to @Tech Lead.
```goal-assessment
{
  "thread_title": "Focus Timer Widget",
  "goal": "Build a 25:00 focus timer widget with keyboard controls",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "recommended_agents": ["Tech Lead", "Builder", "QA Reviewer"]
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            intake_reply,
            &[],
        );
        let coarse = &thread.workflow.as_ref().unwrap().tasks;
        assert_eq!(coarse.len(), 3);
        assert_eq!(coarse[0].title, "Plan approach for Focus Timer Widget");

        // Mark Tech Lead's planning task in_progress (as happens when Tech Lead starts its turn)
        rm.update_and_broadcast_workflow_tasks(&handle, &mut thread, |wf| {
            orchestrator::advance_workflow_tasks_for_turn(
                &mut wf.tasks,
                &lead,
                "implementing",
                "start",
            );
        });
        assert_eq!(
            thread.workflow.as_ref().unwrap().tasks[0].status,
            "in_progress"
        );

        // Drain channel before Tech Lead's plan turn
        while rx.try_recv().is_ok() {}

        // 2. Tech Lead outputs a concrete numbered plan for @Builder (without ```task-updates)
        let tech_lead_plan = r#"I've inspected the frontend layout. Here is the concrete plan for @Builder:

### Implementation Plan
1. **Create focus timer state store**: Add countdown state, pause/resume, and drift-free ticking in `src/lib/timer.ts`.
2. **Build FocusTimer component**: Render MM:SS readout and start/pause/reset controls in `src/lib/FocusTimer.svelte`.
3. **Wire keyboard shortcuts & ARIA live updates**: Support Space and R keys with screen-reader announcements.
4. **Mount FocusTimer in sidebar rail**: Integrate the widget into `App.svelte`.
5. **Verify timer behavior & accessibility** (@QA Reviewer): Run unit tests and check keyboard navigation.

### Re-plan if:
1. Existing sidebar layout overflows on narrow viewports.

Handing off to @Builder."#;

        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &lead,
            tech_lead_plan,
            &[],
        );

        let expanded = &thread.workflow.as_ref().unwrap().tasks;
        // Preserves Tech Lead's completed planning task + all 5 concrete logical steps
        assert_eq!(expanded.len(), 6);
        assert_eq!(expanded[0].title, "Plan approach for Focus Timer Widget");
        assert_eq!(expanded[0].status, "done");
        assert_eq!(expanded[1].title, "Create focus timer state store");
        assert_eq!(expanded[1].owner_bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(expanded[1].status, "pending");
        assert_eq!(expanded[2].title, "Build FocusTimer component");
        assert_eq!(expanded[3].title, "Wire keyboard shortcuts & ARIA live updates");
        assert_eq!(expanded[4].title, "Mount FocusTimer in sidebar rail");
        assert_eq!(expanded[5].title, "Verify timer behavior & accessibility");
        assert_eq!(expanded[5].owner_bot_id.as_deref(), Some("bot-qa-reviewer"));

        let mut saw_expanded_sse = false;
        while let Ok(ev) = rx.try_recv() {
            if let RunEvent::Thread(ThreadStreamEvent::WorkflowUpdated { thread: ev_thr }) = ev {
                if ev_thr.workflow.as_ref().unwrap().tasks.len() == 6 {
                    saw_expanded_sse = true;
                }
            }
        }
        assert!(
            saw_expanded_sse,
            "expected WorkflowUpdated SSE with expanded logical steps"
        );
    }

    #[test]
    fn test_goal_assessment_marks_team_applied_when_recommended_bots_pre_assigned() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let all_bots = db.list_bots().unwrap();
        let chief = all_bots
            .iter()
            .find(|b| b.id == "bot-chief-of-staff")
            .unwrap()
            .clone();

        let mut thread = db
            .create_thread(CreateThreadReq {
                title: "Build fleeting thread creation flow".into(),
                slug: None,
                topic: Some("Build fleeting thread creation flow".into()),
                participant_ids: vec![
                    chief.id.clone(),
                    "bot-tech-lead".into(),
                    "bot-builder".into(),
                ],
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

        let (tx, _rx) = broadcast::channel(32);
        let (stop_tx, _) = watch::channel(StopSignal::Running);
        let handle = Arc::new(ActiveRunHandle {
            run_id: "run-preassigned-team".into(),
            scope_type: "thread".into(),
            scope_id: thread.id.clone(),
            trigger_message_id: None,
            created_at: Utc::now().to_rfc3339(),
            tx,
            stop_tx,
            snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots: vec![],
                thinking_bot: None,
                streaming_text: String::new(),
                active_bot_id: None,
                active_bot_name: None,
                active_activity: None,
                attempt_count: 1,
                updated_at: Utc::now().to_rfc3339(),
            })),
        });
        let mut state = ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: "u-preassigned".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };
        let root_id = thread.id.clone();

        let intake_reply = r#"Let's align on one quick product choice before building.
```goal-assessment
{
  "thread_title": "Fleeting Thread Creation Flow",
  "goal": "Replace modal thread creation with a fleeting in-pane composer",
  "difficulty": "moderate",
  "risk": "low",
  "needs_grill": true,
  "recommended_agents": ["Tech Lead", "Builder"]
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            intake_reply,
            &[],
        );

        let wf = thread.workflow.as_ref().expect("workflow should exist");
        assert!(
            wf.team_applied,
            "team_applied should be true when all recommended bots are already participants"
        );
        assert_eq!(thread.title, "Fleeting Thread Creation Flow");
        assert_eq!(thread.slug, "fleeting-thread-creation-flow");
    }

    #[test]
    fn test_goal_assessment_leaves_team_unapplied_when_recommended_bots_missing() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let all_bots = db.list_bots().unwrap();
        let chief = all_bots
            .iter()
            .find(|b| b.id == "bot-chief-of-staff")
            .unwrap()
            .clone();

        let mut thread = db
            .create_thread(CreateThreadReq {
                title: "Build fleeting thread creation flow".into(),
                slug: None,
                topic: Some("Build fleeting thread creation flow".into()),
                participant_ids: vec![chief.id.clone()],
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

        let (tx, _rx) = broadcast::channel(32);
        let (stop_tx, _) = watch::channel(StopSignal::Running);
        let handle = Arc::new(ActiveRunHandle {
            run_id: "run-auto-team".into(),
            scope_type: "thread".into(),
            scope_id: thread.id.clone(),
            trigger_message_id: None,
            created_at: Utc::now().to_rfc3339(),
            tx,
            stop_tx,
            snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                working_bots: vec![],
                thinking_bot: None,
                streaming_text: String::new(),
                active_bot_id: None,
                active_bot_name: None,
                active_activity: None,
                attempt_count: 1,
                updated_at: Utc::now().to_rfc3339(),
            })),
        });
        let mut state = ThreadRunState {
            thread_id: thread.id.clone(),
            user_msg_id: "u-auto".into(),
            is_main_thread: true,
            pending_responders: VecDeque::new(),
            active_responder_bot_id: None,
            active_responder_bot_ids: vec![],
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            active_handoffs: vec![],
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
            run_started_at: String::new(),
        };
        let root_id = thread.id.clone();

        let intake_reply = r#"Let's align on one quick product choice before building.
```goal-assessment
{
  "thread_title": "Fleeting Thread Creation Flow",
  "goal": "Replace modal thread creation with a fleeting in-pane composer",
  "difficulty": "moderate",
  "risk": "low",
  "needs_grill": true,
  "recommended_agents": ["Tech Lead", "Builder"]
}
```"#;
        rm.process_main_thread_responder_output(
            &handle,
            &mut thread,
            &all_bots,
            &root_id,
            &mut state,
            &chief,
            intake_reply,
            &[],
        );

        let wf = thread.workflow.as_ref().expect("workflow should exist");
        assert!(
            !wf.team_applied,
            "team_applied should remain false in Auto mode when recommended bots are not yet participants"
        );
        assert_eq!(thread.title, "Fleeting Thread Creation Flow");
        assert_eq!(thread.slug, "fleeting-thread-creation-flow");
    }

    #[test]
    fn test_simple_low_risk_routes_directly_to_builder_while_moderate_defers_to_tech_lead() {
        let db = Database::open_in_memory().unwrap();
        let rm = RunManager::new(db.clone());
        let all_bots = db.list_bots().unwrap();
        let chief = all_bots
            .iter()
            .find(|b| b.id == "bot-chief-of-staff")
            .unwrap()
            .clone();

        let make_run_ctx = |thread_id: &str, run_id: &str| {
            let (tx, _rx) = broadcast::channel(32);
            let (stop_tx, _) = watch::channel(StopSignal::Running);
            let handle = Arc::new(ActiveRunHandle {
                run_id: run_id.into(),
                scope_type: "thread".into(),
                scope_id: thread_id.into(),
                trigger_message_id: None,
                created_at: Utc::now().to_rfc3339(),
                tx,
                stop_tx,
                snapshot: Arc::new(RwLock::new(LiveRunSnapshot {
                    working_bots: vec![],
                    thinking_bot: None,
                    streaming_text: String::new(),
                    active_bot_id: None,
                    active_bot_name: None,
                    active_activity: None,
                    attempt_count: 1,
                    updated_at: Utc::now().to_rfc3339(),
                })),
            });
            let state = ThreadRunState {
                thread_id: thread_id.into(),
                user_msg_id: format!("u-{run_id}"),
                is_main_thread: true,
                pending_responders: VecDeque::new(),
                active_responder_bot_id: None,
                active_responder_bot_ids: vec![],
                handoff_queue: VecDeque::new(),
                active_handoff: None,
                active_handoffs: vec![],
                reply_counts: HashMap::new(),
                queued_bot_ids: HashSet::new(),
                turn_transcript: vec![],
                resume_note: None,
                run_started_at: String::new(),
            };
            (handle, state)
        };

        // 1. Simple + low-risk routes directly to Builder in 1 hop (even with Tech Lead in thread)
        let mut simple_thread = db
            .create_thread(CreateThreadReq {
                title: "Fix button label".into(),
                slug: None,
                topic: Some("Fix button label typo".into()),
                participant_ids: vec![
                    chief.id.clone(),
                    "bot-tech-lead".into(),
                    "bot-builder".into(),
                ],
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
        let simple_root_id = simple_thread.id.clone();
        let (simple_handle, mut simple_state) =
            make_run_ctx(&simple_thread.id, "run-simple-direct");

        let simple_reply = r#"Straightforward typo fix, kicking off directly.
```goal-assessment
{
  "thread_title": "Fix Button Label",
  "goal": "Fix typo in submit button label",
  "difficulty": "simple",
  "risk": "low",
  "needs_grill": false,
  "recommended_agents": ["Tech Lead", "Builder"]
}
```"#;
        rm.process_main_thread_responder_output(
            &simple_handle,
            &mut simple_thread,
            &all_bots,
            &simple_root_id,
            &mut simple_state,
            &chief,
            simple_reply,
            &[],
        );

        let simple_targets: Vec<&str> = simple_state
            .handoff_queue
            .iter()
            .map(|h| h.to_bot_id.as_str())
            .collect();
        assert_eq!(
            simple_targets,
            vec!["bot-builder"],
            "simple + low-risk should route directly to Builder in 1 hop"
        );

        // 2. Moderate (non-simple) task with needs_grill=false still defers Builder to Tech Lead
        let mut moderate_thread = db
            .create_thread(CreateThreadReq {
                title: "Refactor auth middleware".into(),
                slug: None,
                topic: Some("Refactor auth middleware".into()),
                participant_ids: vec![
                    chief.id.clone(),
                    "bot-tech-lead".into(),
                    "bot-builder".into(),
                ],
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
        let moderate_root_id = moderate_thread.id.clone();
        let (moderate_handle, mut moderate_state) =
            make_run_ctx(&moderate_thread.id, "run-moderate-defer");

        let moderate_reply = r#"Moderate refactor ready for planning.
```goal-assessment
{
  "thread_title": "Refactor Auth Middleware",
  "goal": "Extract token verification into shared middleware",
  "difficulty": "moderate",
  "risk": "low",
  "needs_grill": false,
  "recommended_agents": ["Builder"]
}
```"#;
        rm.process_main_thread_responder_output(
            &moderate_handle,
            &mut moderate_thread,
            &all_bots,
            &moderate_root_id,
            &mut moderate_state,
            &chief,
            moderate_reply,
            &[],
        );

        let moderate_targets: Vec<&str> = moderate_state
            .handoff_queue
            .iter()
            .map(|h| h.to_bot_id.as_str())
            .collect();
        assert_eq!(
            moderate_targets,
            vec!["bot-tech-lead"],
            "moderate task should defer Builder to Tech Lead first"
        );
    }
}
