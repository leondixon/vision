use crate::artifacts;
use crate::db::Database;
use crate::llm;
use crate::models::*;
use crate::orchestrator;
use crate::routes::{build_bot_workspace_context, build_thread_bot_context, working_bot_from_bot};
use axum::http::StatusCode;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc, watch, RwLock};
use uuid::Uuid;

pub const MAX_RESUME_ATTEMPTS: i64 = 5;
const MAX_HANDOFF_HOPS: u8 = 3;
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
    pub handoff_queue: VecDeque<PersistedHandoffTask>,
    #[serde(default)]
    pub active_handoff: Option<PersistedHandoffTask>,
    #[serde(default)]
    pub reply_counts: HashMap<String, u8>,
    #[serde(default)]
    pub queued_bot_ids: HashSet<String>,
    #[serde(default)]
    pub turn_transcript: Vec<ThreadMessage>,
    #[serde(default)]
    pub resume_note: Option<String>,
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
            if st.active_handoff.is_none() {
                if let Some(active_id) = st.active_responder_bot_id.take() {
                    if st.pending_responders.front().map(String::as_str) != Some(active_id.as_str())
                    {
                        st.pending_responders.push_front(active_id);
                    }
                }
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
        if to_bot.role == "chief_of_staff" {
            continue;
        }
        let max_replies: u8 = if llm::is_tech_lead_bot(to_bot) && llm::is_builder_bot(from_bot) {
            2
        } else {
            1
        };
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

enum StreamStopReason {
    Completed,
    ServerShutdown,
    UserCancelled,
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
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: Vec::new(),
            resume_note: None,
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
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: Vec::new(),
            resume_note: None,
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
                    if let Some(ref handoff) = st.active_handoff {
                        if let Some(ref pickup_id) = handoff.pickup_message_id {
                            let _ = mark_pickup_card_status(&self.db, pickup_id, "failed");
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
                    if let Some(ref h) = st.active_handoff {
                        if let Ok(Some(bot)) = self.db.get_bot(&h.to_bot_id) {
                            let act = if h.task_summary.trim().is_empty() {
                                None
                            } else {
                                Some(h.task_summary.clone())
                            };
                            active_bot_id = Some(bot.id.clone());
                            active_bot_name = Some(bot.name.clone());
                            active_activity = act.clone();
                            working_bots.push(working_bot_from_bot(&bot, act));
                            thinking_bot = Some(thinking_snapshot_from_bot(&bot));
                        }
                    } else if let Some(first_id) = st.pending_responders.front() {
                        if let Ok(Some(bot)) = self.db.get_bot(first_id) {
                            active_bot_id = Some(bot.id.clone());
                            active_bot_name = Some(bot.name.clone());
                            working_bots.push(working_bot_from_bot(&bot, None));
                            thinking_bot = Some(thinking_snapshot_from_bot(&bot));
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
        let mut stop_rx = handle.stop_tx.subscribe();

        // Phase 1: Initial responders (skipped while resuming an in-flight handoff)
        while state.active_handoff.is_none() {
            match *stop_rx.borrow() {
                StopSignal::ServerShutdown => return,
                StopSignal::UserCancelled => {
                    let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
                    thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                    let _ = handle
                        .tx
                        .send(RunEvent::Thread(ThreadStreamEvent::StreamComplete { thread }));
                    return;
                }
                StopSignal::Running => {}
            }
            let Some(responder_id) = state.pending_responders.front().cloned() else {
                break;
            };
            let Some(responder) = all_bots.iter().find(|b| b.id == responder_id).cloned() else {
                state.pending_responders.pop_front();
                state.active_responder_bot_id = None;
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            };

            state.active_responder_bot_id = Some(responder.id.clone());
            self.checkpoint_thread_state(
                &handle.run_id,
                &state,
                Some(&responder.id),
                Some(&responder.name),
                None,
                "",
            );

            let thinking = thinking_snapshot_from_bot(&responder);
            let working = working_bot_from_bot(&responder, None);
            self.update_snapshot(
                handle,
                vec![working.clone()],
                Some(thinking),
                Some(String::new()),
                Some(responder.id.clone()),
                Some(responder.name.clone()),
                None,
            )
            .await;

            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotThinking {
                bot_id: responder.id.clone(),
                bot_name: responder.name.clone(),
                bot_shape: responder.shape.clone(),
                bot_color: responder.color.clone(),
                bot_provider: responder.provider.clone(),
            }));
            let _ = handle
                .tx
                .send(RunEvent::Thread(ThreadStreamEvent::WorkingBotsUpdated {
                    thread_id: thread.id.clone(),
                    bots: vec![working],
                }));

            let mut history: Vec<ThreadMessage> = self
                .db
                .list_thread_messages(&thread.id)
                .unwrap_or_default()
                .into_iter()
                .filter(|m| !is_internal_agent_chatter_msg(m))
                .collect();
            history.extend(state.turn_transcript.iter().cloned());
            let skills = self.db.list_skills(&responder.id).unwrap_or_default();
            let ws_ctx = append_resume_note(
                build_thread_bot_context(&self.db, &responder, &thread),
                state.resume_note.as_deref(),
            );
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
                Some(self.db.clone()),
                Some(art_hook.clone()),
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
                    Some((art, auto_open)) = art_rx.recv() => {
                        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }));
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
                                if !state.is_main_thread {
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

            match stop_reason {
                StreamStopReason::ServerShutdown => {
                    drop(llm_rx);
                    self.checkpoint_thread_state(
                        &handle.run_id,
                        &state,
                        Some(&responder.id),
                        Some(&responder.name),
                        None,
                        &full_text,
                    );
                    return;
                }
                StreamStopReason::UserCancelled => {
                    drop(llm_rx);
                    let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
                    thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                    let _ = handle
                        .tx
                        .send(RunEvent::Thread(ThreadStreamEvent::StreamComplete { thread }));
                    return;
                }
                StreamStopReason::Completed => {}
            }

            while let Ok((art, auto_open)) = art_rx.try_recv() {
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::ArtifactCreated {
                        artifact: art,
                        auto_open,
                    }));
            }
            if !state.is_main_thread && !had_error {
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

            if !had_error {
                let (stripped_content, artifact_blocks) =
                    artifacts::parse_artifact_blocks(&full_text);
                let clean_prose = orchestrator::strip_acp_activity_markers(&stripped_content);
                let (after_goal_prose, parsed_goal_assessment) = if state.is_main_thread {
                    orchestrator::parse_goal_assessment(&clean_prose)
                } else {
                    (clean_prose.clone(), None)
                };
                let (visible_prose, parsed_spec_draft) = if state.is_main_thread {
                    orchestrator::parse_spec_draft(&after_goal_prose)
                } else {
                    (after_goal_prose, None)
                };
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
                let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, &all_bots);
                let tool_art_ids = art_hook.take_created_ids();

                if state.is_main_thread {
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

                    let to_bot_id = resolve_chatter_recipient(&responder.id, &reply_mentions, &all_bots);
                    let handoff_lbl = if to_bot_id.is_some() { Some("Handoff") } else { None };
                    persist_agent_chatter(
                        &self.db,
                        &mut thread,
                        handle,
                        &responder,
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
                    let mut simple_goal_fallback_bot_id: Option<String> = None;
                    let mut simple_goal_text: Option<String> = None;

                    if let Some(assessment) = parsed_goal_assessment {
                        let (rec_team_id, rec_team_name, rec_bot_ids, rec_bot_names) =
                            resolve_recommended_team_and_bots(
                                &self.db,
                                &all_bots,
                                assessment.recommended_team.as_deref(),
                                &assessment.recommended_agents,
                            );
                        let needs_grill = orchestrator::is_complex_assessment(&assessment);
                        let stage = if needs_grill {
                            "grilling".to_string()
                        } else {
                            "implementing".to_string()
                        };
                        let mut team_applied = false;

                        if !needs_grill && !rec_bot_ids.is_empty() {
                            for bid in &rec_bot_ids {
                                if !thread.participants.iter().any(|p| p.bot_id == *bid) {
                                    if let Ok(Some((participant, updated_thread))) =
                                        self.db.add_thread_participant(&thread.id, bid, false)
                                    {
                                        thread = updated_thread;
                                        let _ = handle.tx.send(RunEvent::Thread(
                                            ThreadStreamEvent::ParticipantAdded {
                                                participant,
                                                thread: thread.clone(),
                                            },
                                        ));
                                    }
                                }
                                if simple_goal_fallback_bot_id.is_none() && bid != &responder.id {
                                    if all_bots
                                        .iter()
                                        .any(|b| b.id == *bid && b.role != "chief_of_staff")
                                    {
                                        simple_goal_fallback_bot_id = Some(bid.clone());
                                    }
                                }
                            }
                            team_applied = true;
                            simple_goal_text = Some(assessment.goal.clone());
                        }

                        let wf = ThreadWorkflow {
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
                            spec_markdown: String::new(),
                            spec_message_id: None,
                            spec_approved_at: None,
                            updated_at: Utc::now().to_rfc3339(),
                        };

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
                                .attach_artifacts_to_message(&tool_art_ids, &goal_msg.id)
                                .unwrap_or_default();
                            goal_msg.artifacts = attached;
                            thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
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
                                                thread = self
                                                    .db
                                                    .get_thread(&thread.id)
                                                    .ok()
                                                    .flatten()
                                                    .unwrap_or(thread);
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
                            rationale: String::new(),
                            recommended_team_id: None,
                            recommended_team_name: None,
                            recommended_bot_ids: Vec::new(),
                            recommended_bot_names: Vec::new(),
                            team_applied: false,
                            spec_markdown: String::new(),
                            spec_message_id: None,
                            spec_approved_at: None,
                            updated_at: Utc::now().to_rfc3339(),
                        });
                        wf.stage = "spec_review".to_string();
                        wf.spec_markdown = spec_md.clone();
                        wf.spec_approved_at = None;
                        wf.updated_at = Utc::now().to_rfc3339();

                        let settled_count = self
                            .db
                            .list_thread_decisions(&root_thread_id, None)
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
                                thread = updated_thread;
                            }
                            let attached = self
                                .db
                                .attach_artifacts_to_message(&tool_art_ids, &spec_msg.id)
                                .unwrap_or_default();
                            spec_msg.artifacts = attached;
                            thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                                message: spec_msg,
                                thread: thread.clone(),
                            }));
                            let _ = handle.tx.send(RunEvent::Thread(
                                ThreadStreamEvent::WorkflowUpdated {
                                    thread: thread.clone(),
                                },
                            ));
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
                                .attach_artifacts_to_message(&tool_art_ids, &status_msg.id)
                                .unwrap_or_default();
                            if !artifact_blocks.is_empty() {
                                let persisted = artifacts::persist_parsed_artifact_blocks(
                                    &self.db,
                                    "thread",
                                    Some(&root_thread_id),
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
                            thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                                message: status_msg,
                                thread: thread.clone(),
                            }));
                        }
                    }

                    if !decisions_already_handled && !extracted.is_empty() {
                        if let Ok((all_matched, newly_created)) =
                            self.db.ensure_decisions_from_extracted(
                                &thread.id,
                                status_msg_id.as_deref(),
                                &extracted,
                                None,
                            )
                        {
                            if !all_matched.is_empty() {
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
                                    thread =
                                        self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                                    let _ =
                                        handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                                            message: dec_msg,
                                            thread: thread.clone(),
                                        }));
                                }
                            }
                        }
                    }

                    let handoff_source_id = status_msg_id
                        .as_deref()
                        .unwrap_or(state.user_msg_id.as_str())
                        .to_string();
                    if !workflow_blocks_handoffs(&thread) {
                        enqueue_handoffs(
                            &responder,
                            &handoff_source_id,
                            &final_content,
                            &reply_mentions,
                            0,
                            &thread,
                            &all_bots,
                            &mut state,
                        );
                        if state.handoff_queue.is_empty() {
                            if let (Some(bot_id), Some(goal_str)) =
                                (simple_goal_fallback_bot_id, simple_goal_text)
                            {
                                state.queued_bot_ids.insert(bot_id.clone());
                                state.handoff_queue.push_back(PersistedHandoffTask {
                                    from_bot_id: responder.id.clone(),
                                    source_message_id: handoff_source_id,
                                    to_bot_id: bot_id,
                                    task_summary: goal_str,
                                    hop: 1,
                                    pickup_message_id: None,
                                });
                            }
                        }
                    }
                } else if let Ok(mut bot_msg) = self.db.insert_thread_message(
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
            }

            state.pending_responders.pop_front();
            state.active_responder_bot_id = None;
            state.resume_note = None;
            self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
        }

        // Phase 2: Bounded 3-hop handoff queue
        loop {
            let mut task = if let Some(active) = state.active_handoff.take() {
                active
            } else if let Some(next) = state.handoff_queue.pop_front() {
                next
            } else {
                break;
            };

            state.queued_bot_ids.remove(&task.to_bot_id);
            let Some(responder) = all_bots.iter().find(|b| b.id == task.to_bot_id).cloned() else {
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            };
            let Some(from_bot) = all_bots.iter().find(|b| b.id == task.from_bot_id).cloned() else {
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            };
            if responder.role == "chief_of_staff" {
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            }
            let max_replies: u8 = if llm::is_tech_lead_bot(&responder) && llm::is_builder_bot(&from_bot)
            {
                2
            } else {
                1
            };
            if task.pickup_message_id.is_none()
                && state.reply_counts.get(&task.to_bot_id).copied().unwrap_or(0) >= max_replies
            {
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            }

            // 1. Reuse existing pickup card on resume, or insert a new one
            let mut pickup_meta = json!({
                "kind": "handoff_pickup",
                "status": "in_progress",
                "from_bot_id": from_bot.id,
                "from_bot_name": from_bot.name,
                "from_bot_shape": from_bot.shape,
                "from_bot_color": from_bot.color,
                "to_bot_id": responder.id,
                "to_bot_name": responder.name,
                "to_bot_shape": responder.shape,
                "to_bot_color": responder.color,
                "source_message_id": task.source_message_id,
                "source_thread_id": thread.id,
                "source_thread_slug": thread.slug,
                "task_summary": task.task_summary,
            });
            let pickup_msg = if let Some(ref existing_id) = task.pickup_message_id {
                self.db.get_thread_message(existing_id).ok().flatten()
            } else {
                let pickup_content = format!(
                    "Picking this up from @{} — {}",
                    from_bot.name, task.task_summary
                );
                match self.db.insert_thread_message(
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
                        task.pickup_message_id = Some(m.id.clone());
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

            let activity = if task.task_summary.trim().is_empty() {
                None
            } else {
                Some(task.task_summary.clone())
            };
            state.active_handoff = Some(task.clone());
            self.checkpoint_thread_state(
                &handle.run_id,
                &state,
                Some(&responder.id),
                Some(&responder.name),
                activity.as_deref(),
                "",
            );

            match *stop_rx.borrow() {
                StopSignal::ServerShutdown => return,
                StopSignal::UserCancelled => {
                    if let Some(ref pmsg) = pickup_msg {
                        if let Some(updated_pickup) =
                            mark_pickup_card_status(&self.db, &pmsg.id, "cancelled")
                        {
                            let _ = handle
                                .tx
                                .send(RunEvent::Thread(ThreadStreamEvent::MessageUpdated {
                                    message: updated_pickup,
                                }));
                        }
                    }
                    let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
                    thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                    let _ = handle
                        .tx
                        .send(RunEvent::Thread(ThreadStreamEvent::StreamComplete { thread }));
                    return;
                }
                StopSignal::Running => {}
            }

            let thinking = thinking_snapshot_from_bot(&responder);
            let working = working_bot_from_bot(&responder, activity.clone());
            self.update_snapshot(
                handle,
                vec![working.clone()],
                Some(thinking),
                Some(String::new()),
                Some(responder.id.clone()),
                Some(responder.name.clone()),
                activity,
            )
            .await;

            let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotThinking {
                bot_id: responder.id.clone(),
                bot_name: responder.name.clone(),
                bot_shape: responder.shape.clone(),
                bot_color: responder.color.clone(),
                bot_provider: responder.provider.clone(),
            }));
            let _ = handle
                .tx
                .send(RunEvent::Thread(ThreadStreamEvent::WorkingBotsUpdated {
                    thread_id: thread.id.clone(),
                    bots: vec![working],
                }));

            let mut history: Vec<ThreadMessage> = self
                .db
                .list_thread_messages(&thread.id)
                .unwrap_or_default()
                .into_iter()
                .filter(|m| !is_internal_agent_chatter_msg(m))
                .collect();
            history.extend(state.turn_transcript.iter().cloned());
            let skills = self.db.list_skills(&responder.id).unwrap_or_default();
            let ws_ctx = append_resume_note(
                build_thread_bot_context(&self.db, &responder, &thread),
                state.resume_note.as_deref(),
            );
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
                Some(self.db.clone()),
                Some(art_hook.clone()),
            );

            let mut full_text = String::new();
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
                    Some((art, auto_open)) = art_rx.recv() => {
                        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }));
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

            match stop_reason {
                StreamStopReason::ServerShutdown => {
                    drop(llm_rx);
                    let act = (!task.task_summary.trim().is_empty())
                        .then_some(task.task_summary.as_str());
                    self.checkpoint_thread_state(
                        &handle.run_id,
                        &state,
                        Some(&responder.id),
                        Some(&responder.name),
                        act,
                        &full_text,
                    );
                    return;
                }
                StreamStopReason::UserCancelled => {
                    drop(llm_rx);
                    if let Some(ref pmsg) = pickup_msg {
                        if let Some(updated_pickup) =
                            mark_pickup_card_status(&self.db, &pmsg.id, "cancelled")
                        {
                            let _ = handle
                                .tx
                                .send(RunEvent::Thread(ThreadStreamEvent::MessageUpdated {
                                    message: updated_pickup,
                                }));
                        }
                    }
                    let _ = self.db.finish_agent_run(&handle.run_id, "cancelled", None);
                    thread = self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                    let _ = handle
                        .tx
                        .send(RunEvent::Thread(ThreadStreamEvent::StreamComplete { thread }));
                    return;
                }
                StreamStopReason::Completed => {}
            }

            while let Ok((art, auto_open)) = art_rx.try_recv() {
                let _ = handle
                    .tx
                    .send(RunEvent::Thread(ThreadStreamEvent::ArtifactCreated {
                        artifact: art,
                        auto_open,
                    }));
            }

            if had_error {
                if let Some(ref pmsg) = pickup_msg {
                    if let Some(updated_pickup) =
                        mark_pickup_card_status(&self.db, &pmsg.id, "failed")
                    {
                        let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::MessageUpdated {
                            message: updated_pickup,
                        }));
                    }
                }
                state.active_handoff = None;
                state.resume_note = None;
                self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
                continue;
            }

            let (stripped_content, artifact_blocks) = artifacts::parse_artifact_blocks(&full_text);
            let clean_prose = orchestrator::strip_workflow_blocks(
                &orchestrator::strip_acp_activity_markers(&stripped_content),
            );
            let final_content = if clean_prose.trim().is_empty() {
                if !artifact_blocks.is_empty() {
                    "Opened in Viewer.".to_string()
                } else {
                    "Done.".to_string()
                }
            } else {
                clean_prose
            };
            let (reply_mentions, _) = orchestrator::extract_mentions(&final_content, &all_bots);
            let tool_art_ids = art_hook.take_created_ids();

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

            let next_to_bot = resolve_chatter_recipient(&responder.id, &reply_mentions, &all_bots)
                .or_else(|| Some(task.from_bot_id.clone()));
            let chatter_label = if task.task_summary.trim().is_empty() {
                Some("Work update")
            } else {
                Some(task.task_summary.as_str())
            };
            persist_agent_chatter(
                &self.db,
                &mut thread,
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

            let pickup_msg_id = pickup_msg.as_ref().map(|m| m.id.clone());
            if let Some(ref pmsg) = pickup_msg {
                if let Some(ref existing_meta) = pmsg.metadata {
                    pickup_meta = existing_meta.clone();
                }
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
                            Some(&root_thread_id),
                            Some(&pmsg.id),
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
                    Some(&root_thread_id),
                    None,
                    Some(&responder.id),
                    &artifact_blocks,
                );
                for (art, auto_open) in persisted {
                    let _ = handle
                        .tx
                        .send(RunEvent::Thread(ThreadStreamEvent::ArtifactCreated {
                            artifact: art,
                            auto_open,
                        }));
                }
            }

            if thread.decision_id.is_none() {
                let extracted = orchestrator::extract_decisions_from_markdown(&final_content);
                if !extracted.is_empty() {
                    if let Ok((all_matched, newly_created)) = self.db.ensure_decisions_from_extracted(
                        &root_thread_id,
                        pickup_msg_id.as_deref(),
                        &extracted,
                        current_side_thread_id.as_deref(),
                    ) {
                        if !all_matched.is_empty() {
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
                                thread =
                                    self.db.get_thread(&thread.id).ok().flatten().unwrap_or(thread);
                                let _ = handle.tx.send(RunEvent::Thread(ThreadStreamEvent::BotDone {
                                    message: dec_msg,
                                    thread: thread.clone(),
                                }));
                            }
                        }
                    }
                }
            }

            let next_source_id = pickup_msg_id
                .as_deref()
                .unwrap_or(task.source_message_id.as_str())
                .to_string();
            if !workflow_blocks_handoffs(&thread) {
                enqueue_handoffs(
                    &responder,
                    &next_source_id,
                    &final_content,
                    &reply_mentions,
                    task.hop,
                    &thread,
                    &all_bots,
                    &mut state,
                );
            }

            state.active_handoff = None;
            state.resume_note = None;
            self.checkpoint_thread_state(&handle.run_id, &state, None, None, None, "");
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

        let (art_tx, mut art_rx) = mpsc::channel::<(Artifact, bool)>(16);
        let art_hook = llm::ArtifactToolHook::new("bot", Some(bot.id.clone()), Some(art_tx));
        let mut llm_rx = llm::stream_reply_with_context(
            bot.clone(),
            history,
            skills,
            settings.clone(),
            extra_ctx,
            workspace_bots.clone(),
            Some(self.db.clone()),
            Some(art_hook.clone()),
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
                Some((art, auto_open)) = art_rx.recv() => {
                    let _ = handle.tx.send(RunEvent::Bot(StreamEvent::ArtifactCreated {
                        artifact: art,
                        auto_open,
                    }));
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

        while let Ok((art, auto_open)) = art_rx.try_recv() {
            let _ = handle.tx.send(RunEvent::Bot(StreamEvent::ArtifactCreated {
                artifact: art,
                auto_open,
            }));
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
                let tool_art_ids = art_hook.take_created_ids();
                let mut attached = self
                    .db
                    .attach_artifacts_to_message(&tool_art_ids, &assistant_msg.id)
                    .unwrap_or_default();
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

                let trigger_ids = if kickoff_mentions.is_empty() {
                    participant_ids
                } else {
                    kickoff_mentions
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
            handoff_queue: queue.clone(),
            active_handoff: Some(PersistedHandoffTask {
                from_bot_id: "bot-tech-lead".into(),
                source_message_id: "msg-src-1".into(),
                to_bot_id: "bot-builder".into(),
                task_summary: "Implement persistence — ✅".into(),
                hop: 1,
                pickup_message_id: Some("msg-pickup-1".into()),
            }),
            reply_counts: counts.clone(),
            queued_bot_ids: HashSet::from(["bot-qa-reviewer".to_string()]),
            turn_transcript: transcript.clone(),
            resume_note: None,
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
        assert_eq!(
            st.active_handoff.as_ref().and_then(|h| h.pickup_message_id.as_deref()),
            Some("msg-pickup-1")
        );
        assert_eq!(st.handoff_queue.len(), 1);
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
            handoff_queue: VecDeque::new(),
            active_handoff: None,
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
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
            handoff_queue: VecDeque::new(),
            active_handoff: Some(PersistedHandoffTask {
                from_bot_id: "bot-tech-lead".into(),
                source_message_id: "msg-src".into(),
                to_bot_id: "bot-builder".into(),
                task_summary: "Work".into(),
                hop: 1,
                pickup_message_id: Some(pickup.id.clone()),
            }),
            reply_counts: HashMap::new(),
            queued_bot_ids: HashSet::new(),
            turn_transcript: vec![],
            resume_note: None,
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
    fn test_workflow_blocks_handoffs_helper() {
        let db = Database::open_in_memory().unwrap();
        let mut thread = db
            .create_thread(CreateThreadReq {
                title: "Handoff Gate".into(),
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

        assert!(!workflow_blocks_handoffs(&thread));

        for (stage, expected_blocked) in [
            ("intake", false),
            ("grilling", true),
            ("spec_review", true),
            ("implementing", false),
            ("done", false),
        ] {
            thread.workflow = Some(ThreadWorkflow {
                stage: stage.to_string(),
                ..Default::default()
            });
            assert_eq!(
                workflow_blocks_handoffs(&thread),
                expected_blocked,
                "stage={stage}"
            );
        }
    }
}
