use crate::db::Database;
use crate::external_integrations::{ExternalIntegrations, LinearIssue, LinearViewer};
use crate::models::{AttachedContextItem, Chat};
use crate::routes::AppState;
use crate::swarm::backends::RunningProcesses;
use crate::team::db as team_db;
use crate::team::models::{
    NewActionCard, TeamChatOutcomeRecord, TeamMessageRecord, TeamPersonaRecord, TeamRunnerInfo,
    TeamTriggerRecord, TeamWsEvent, TriggerPersonaResponse,
};
use crate::team::{runtime, workspace};
use crate::ws::ServerEvent;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, Mutex};
use uuid::Uuid;

pub const MAX_QUEUED_TRIGGERS: usize = 10;
pub const MAX_TRIGGERS_PER_MINUTE: usize = 30;

/// Shared CLI & workflow guidance for Personal Bots collaborating with external
/// Grok Bots (e.g. a PM GrokBot) and preparing ready-to-review work in Bot Inbox.
pub const PERSONAL_BOT_CLI_GUIDANCE: &str = r#"### Bot Inbox, Grok Bots & UI Controls

- Ask external Grok Bots (such as a PM GrokBot) for prioritized work items or context:
  ```sh
  clankers grok-bot list
  clankers grok-bot ask <bot> "<prompt>"
  ```
- Stage a **lightweight draft work item** in the user's **Inbox** (preferred when reacting to `linear.issue` or `grok_bot.reply` updates — pre-fills the prompt & Linear context without running a coding agent until the user clicks **Start working**):
  First check `clankers chats list --inbox --json` and `clankers work list --json` so you don't duplicate an already-staged or in-flight ticket. Then stage the draft:
  ```sh
  clankers chats create --inbox --inbox-badge "Suggested" \
    --title "ENG-123: Short ticket title" \
    --inbox-summary "Assigned to you · 1-sentence why/context" \
    --draft-prompt "Concrete starting prompt for this work item..." \
    --context-json '[{"id":"linear-ENG-123","kind":"linear","ref_id":"ENG-123","title":"...","url":"https://linear.app/...","snippet":"..."}]' \
    --project <id> --worktree
  ```
- Or stage proactive work with an immediate prep turn (isolated worktree + initial prep turn):
  ```sh
  clankers chats create --inbox --inbox-badge "Prepping" --inbox-summary "..." \
    --project <id> --worktree --prompt "..." --wait
  ```
- Update the Bot Inbox badge & summary once your spec, plan, or initial pass is ready:
  ```sh
  clankers chats update <chat-id> --inbox-badge "Spec ready" --inbox-summary "..."
  ```
- Surface finished work or notify the user in the Clankers UI:
  ```sh
  clankers ui open chat --id <chat-id>
  clankers ui toast "..."
  ```"#;

#[derive(Default)]
struct PersonaTurnSlot {
    running: bool,
    queue: VecDeque<TeamTriggerRecord>,
    cancel_tx: Option<oneshot::Sender<()>>,
}

#[derive(Clone)]
pub struct TeamRunner {
    workspace_root: PathBuf,
    turn_slots: Arc<StdMutex<HashMap<String, PersonaTurnSlot>>>,
    last_tick_at: Arc<Mutex<Option<String>>>,
    http: reqwest::Client,
    allow_external_llm: bool,
    automation_tokens: Arc<StdMutex<HashMap<String, String>>>,
    turn_posted: Arc<StdMutex<HashMap<String, Option<String>>>>,
    trigger_rate_limits: Arc<StdMutex<HashMap<String, VecDeque<Instant>>>>,
    cursor_procs: RunningProcesses,
}

/// Panic-safe RAII guard that always releases the persona's running slot on drop.
struct TurnSlotGuard {
    turn_slots: Arc<StdMutex<HashMap<String, PersonaTurnSlot>>>,
    persona_id: String,
    active: bool,
}

impl Drop for TurnSlotGuard {
    fn drop(&mut self) {
        if self.active {
            if let Ok(mut map) = self.turn_slots.lock() {
                if let Some(slot) = map.get_mut(&self.persona_id) {
                    slot.running = false;
                    slot.cancel_tx = None;
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunnerContext {
    pub recent_outcomes: Vec<TeamChatOutcomeRecord>,
    pub recent_chats: Vec<Chat>,
    pub recent_messages: Vec<TeamMessageRecord>,
    pub existing_ref_codes: HashSet<String>,
    pub open_linear_issues: Vec<LinearIssue>,
    pub active_work_items: Vec<crate::work::WorkItem>,
}

#[derive(Debug, Clone)]
pub struct PersonaOutput {
    pub text: String,
    pub action_card: Option<NewActionCard>,
}

#[derive(Debug, Deserialize)]
struct LlmResponsePayload {
    text: String,
    #[serde(default)]
    action_card: Option<LlmActionCardPayload>,
}

#[derive(Debug, Deserialize)]
struct LlmActionCardPayload {
    #[serde(default = "default_card_kind")]
    kind: String,
    ref_code: String,
    title: String,
    summary: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    suggested_prompt: String,
    #[serde(default)]
    url: Option<String>,
}

fn default_card_kind() -> String {
    "chat".to_string()
}

impl Default for TeamRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl TeamRunner {
    /// Creates a `TeamRunner` backed by an isolated temporary workspace root.
    /// Kept for backward compatibility with existing tests and standalone builds.
    pub fn new() -> Self {
        let tmp_root = env::temp_dir()
            .join(format!("clankers-team-{}", Uuid::new_v4()))
            .join("workspaces");
        Self::from_workspace_root(tmp_root)
    }

    /// Creates a `TeamRunner` whose persona workspaces live under `<data_dir>/team/workspaces`.
    pub fn with_data_dir(data_dir: &Path) -> Self {
        let abs_data = if data_dir.is_absolute() {
            data_dir.to_path_buf()
        } else {
            env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(data_dir)
        };
        Self::from_workspace_root(abs_data.join("team").join("workspaces"))
    }

    fn from_workspace_root(workspace_root: PathBuf) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(14))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let disabled_env = env::var("CLANKERS_TEAM_DISABLE_LLM")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);
        Self {
            workspace_root,
            turn_slots: Arc::new(StdMutex::new(HashMap::new())),
            last_tick_at: Arc::new(Mutex::new(None)),
            http,
            allow_external_llm: !cfg!(test) && !disabled_env,
            automation_tokens: Arc::new(StdMutex::new(HashMap::new())),
            turn_posted: Arc::new(StdMutex::new(HashMap::new())),
            trigger_rate_limits: Arc::new(StdMutex::new(HashMap::new())),
            cursor_procs: RunningProcesses::default(),
        }
    }

    #[cfg(test)]
    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    pub fn workspace_dir_for(&self, persona_id: &str) -> Result<PathBuf, String> {
        workspace::persona_workspace_dir(&self.workspace_root, persona_id)
    }

    pub fn workspace_dir_string(&self, persona_id: &str) -> String {
        self.workspace_dir_for(persona_id)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    pub fn hydrate_persona(&self, mut persona: TeamPersonaRecord) -> TeamPersonaRecord {
        persona.workspace_dir = self.workspace_dir_string(&persona.id);
        persona
    }

    pub fn hydrate_personas(&self, personas: Vec<TeamPersonaRecord>) -> Vec<TeamPersonaRecord> {
        personas
            .into_iter()
            .map(|p| self.hydrate_persona(p))
            .collect()
    }

    pub fn allow_external_llm(&self) -> bool {
        self.allow_external_llm
    }

    pub fn http_client(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn cursor_procs(&self) -> RunningProcesses {
        self.cursor_procs.clone()
    }

    /// Returns the existing in-process automation token for `persona_id`, or mints one if missing.
    pub fn ensure_automation_token(
        &self,
        state: &AppState,
        persona_id: &str,
        ws_dir: &Path,
    ) -> String {
        let mut cache = self.automation_tokens.lock().unwrap();
        if let Some(existing) = cache.get(persona_id) {
            if state.session_tokens.lookup(existing).is_some() {
                return existing.clone();
            }
        }
        let chat_id = format!("team-automation:{persona_id}");
        let info = state
            .session_tokens
            .mint(&chat_id, "team-automation", &ws_dir.to_string_lossy());
        cache.insert(persona_id.to_string(), info.token.clone());
        info.token
    }

    /// Ensures the persona's automation token is minted and its workspace files are synced.
    pub fn sync_persona_workspace(
        &self,
        state: &AppState,
        persona: &TeamPersonaRecord,
    ) -> Result<PathBuf, String> {
        let ws_dir = self.workspace_dir_for(&persona.id)?;
        let token = self.ensure_automation_token(state, &persona.id, &ws_dir);
        let port = if state.port == 0 { 47821 } else { state.port };
        let api_url = format!("http://127.0.0.1:{port}");
        workspace::sync_persona_workspace(&self.workspace_root, persona, &api_url, &token)
    }

    /// Synchronously mints automation tokens and syncs workspaces for all personas in DB.
    pub fn sync_all_workspaces(&self, state: &AppState) {
        if let Ok(personas) = team_db::list_personas(&state.db) {
            for persona in &personas {
                if let Err(e) = self.sync_persona_workspace(state, persona) {
                    eprintln!(
                        "Warning: failed to sync workspace for persona '{}': {e}",
                        persona.id
                    );
                }
            }
        }
    }

    /// Stops any active turn, revokes tokens, evicts ACP sessions, and moves workspace to `.trash`.
    pub async fn cleanup_deleted_persona(&self, state: &AppState, persona_id: &str) {
        let _ = self.stop_persona(persona_id);
        if let Ok(mut map) = self.turn_slots.lock() {
            map.remove(persona_id);
        }
        if let Ok(mut cache) = self.automation_tokens.lock() {
            cache.remove(persona_id);
        }
        if let Ok(mut posted) = self.turn_posted.lock() {
            posted.remove(persona_id);
        }
        state
            .session_tokens
            .revoke_for_chat(&format!("team:{persona_id}"));
        state
            .session_tokens
            .revoke_for_chat(&format!("team-automation:{persona_id}"));
        state
            .acp_manager
            .evict_chat_sessions(&format!("team:{persona_id}"))
            .await;
        if let Err(e) = workspace::archive_persona_workspace(&self.workspace_root, persona_id) {
            eprintln!(
                "Warning: failed to archive workspace for deleted persona '{persona_id}': {e}"
            );
        }
    }

    pub fn clear_turn_posted(&self, persona_id: &str) {
        if let Ok(mut map) = self.turn_posted.lock() {
            map.remove(persona_id);
        }
    }

    pub fn mark_turn_posted(&self, persona_id: &str, message_id: &str) {
        if let Ok(mut map) = self.turn_posted.lock() {
            map.insert(persona_id.to_string(), Some(message_id.to_string()));
        }
    }

    pub fn take_turn_posted(&self, persona_id: &str) -> Option<Option<String>> {
        self.turn_posted
            .lock()
            .ok()
            .and_then(|mut map| map.remove(persona_id))
    }

    /// Sliding 60-second window rate limiter: max 30 triggers/minute per persona.
    pub fn check_and_record_trigger_rate(&self, persona_id: &str) -> bool {
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut map = self.trigger_rate_limits.lock().unwrap();
        let bucket = map.entry(persona_id.to_string()).or_default();
        while let Some(&front) = bucket.front() {
            if now.duration_since(front) >= window {
                bucket.pop_front();
            } else {
                break;
            }
        }
        if bucket.len() >= MAX_TRIGGERS_PER_MINUTE {
            return false;
        }
        bucket.push_back(now);
        true
    }

    pub fn stop_persona(&self, persona_id: &str) -> bool {
        let cancel_tx = {
            let mut map = self.turn_slots.lock().unwrap();
            if let Some(slot) = map.get_mut(persona_id) {
                if slot.running {
                    slot.cancel_tx.take()
                } else {
                    None
                }
            } else {
                None
            }
        };
        let stopped = if let Some(tx) = cancel_tx {
            let _ = tx.send(());
            true
        } else {
            false
        };
        self.cursor_procs
            .kill_member(&format!("persona-{persona_id}"));
        stopped
    }

    /// Enqueues a trigger for `persona`, handling dedupe, DB persistence, WS broadcast,
    /// single-turn-per-persona execution, and in-memory queueing (max 10, coalesced).
    pub fn enqueue_trigger(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        event: String,
        source: String,
        payload: Option<Value>,
        dedupe_key: Option<String>,
    ) -> Result<TriggerPersonaResponse, String> {
        let norm_dedupe = dedupe_key
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let trigger = TeamTriggerRecord {
            id: format!("trg_{}", Uuid::new_v4()),
            persona_id: persona.id.clone(),
            source,
            event,
            payload,
            dedupe_key: norm_dedupe,
            status: "queued".to_string(),
            error: None,
            message_id: None,
            created_at: Utc::now().to_rfc3339(),
            started_at: None,
            finished_at: None,
        };

        if let Some(existing) = team_db::insert_trigger_if_not_deduped(&state.db, &trigger)? {
            return Ok(TriggerPersonaResponse {
                trigger_id: existing.id,
                persona_id: persona.id,
                status: "deduped".to_string(),
                runtime: persona.runtime,
            });
        }
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::TriggerUpdated {
                trigger: trigger.clone(),
            }));

        let (start_now, dropped_trigger) = {
            let mut map = self.turn_slots.lock().unwrap();
            let slot = map.entry(persona.id.clone()).or_default();
            if !slot.running {
                slot.running = true;
                let (stop_tx, stop_rx) = oneshot::channel::<()>();
                slot.cancel_tx = Some(stop_tx);
                (Some(stop_rx), None)
            } else {
                let dropped = if slot.queue.len() >= MAX_QUEUED_TRIGGERS {
                    slot.queue.pop_front()
                } else {
                    None
                };
                slot.queue.push_back(trigger.clone());
                (None, dropped)
            }
        };

        if let Some(dropped) = dropped_trigger {
            let now = Utc::now().to_rfc3339();
            if let Ok(Some(rec)) = team_db::update_trigger_status(
                &state.db,
                &dropped.id,
                "failed",
                None,
                Some(&now),
                Some("Dropped due to trigger queue overflow (max 10)"),
                None,
            ) {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::TriggerUpdated { trigger: rec }));
            }
        }

        let trigger_id = trigger.id.clone();
        let status = if let Some(stop_rx) = start_now {
            self.spawn_turn_worker(state, persona.id.clone(), vec![trigger], stop_rx);
            "started"
        } else {
            "queued"
        };

        Ok(TriggerPersonaResponse {
            trigger_id,
            persona_id: persona.id,
            status: status.to_string(),
            runtime: persona.runtime,
        })
    }

    fn spawn_turn_worker(
        &self,
        state: AppState,
        persona_id: String,
        initial_batch: Vec<TeamTriggerRecord>,
        initial_stop_rx: oneshot::Receiver<()>,
    ) {
        let runner = self.clone();
        tokio::spawn(async move {
            let mut guard = TurnSlotGuard {
                turn_slots: runner.turn_slots.clone(),
                persona_id: persona_id.clone(),
                active: true,
            };

            let mut batch = initial_batch;
            let mut stop_rx = initial_stop_rx;

            loop {
                runtime::execute_trigger_batch(
                    state.clone(),
                    runner.clone(),
                    persona_id.clone(),
                    batch,
                    stop_rx,
                )
                .await;

                // Drain any triggers queued while the turn was running and coalesce them.
                let next = {
                    let mut map = runner.turn_slots.lock().unwrap();
                    if let Some(slot) = map.get_mut(&persona_id) {
                        if !slot.queue.is_empty() {
                            let drained: Vec<TeamTriggerRecord> = slot.queue.drain(..).collect();
                            let (next_tx, next_rx) = oneshot::channel::<()>();
                            slot.cancel_tx = Some(next_tx);
                            Some((drained, next_rx))
                        } else {
                            slot.running = false;
                            slot.cancel_tx = None;
                            None
                        }
                    } else {
                        None
                    }
                };

                match next {
                    Some((next_batch, next_rx)) => {
                        batch = next_batch;
                        stop_rx = next_rx;
                    }
                    None => {
                        guard.active = false;
                        break;
                    }
                }
            }
        });
    }

    pub async fn runner_info(&self) -> TeamRunnerInfo {
        let mut running_persona_ids: Vec<String> = self
            .turn_slots
            .lock()
            .map(|map| {
                map.iter()
                    .filter_map(|(pid, slot)| slot.running.then(|| pid.clone()))
                    .collect()
            })
            .unwrap_or_default();
        running_persona_ids.sort();
        let last_tick_at = self.last_tick_at.lock().await.clone();
        TeamRunnerInfo {
            running_persona_ids,
            last_tick_at,
        }
    }

    pub async fn set_last_tick_now(&self) {
        let mut guard = self.last_tick_at.lock().await;
        *guard = Some(Utc::now().to_rfc3339());
    }

    fn try_acquire(&self, persona_id: &str) -> Option<TurnSlotGuard> {
        let mut map = self.turn_slots.lock().ok()?;
        let slot = map.entry(persona_id.to_string()).or_default();
        if !slot.running {
            slot.running = true;
            Some(TurnSlotGuard {
                turn_slots: self.turn_slots.clone(),
                persona_id: persona_id.to_string(),
                active: true,
            })
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(crate) fn test_hold_running_slot(&self, persona_id: &str) -> Option<oneshot::Receiver<()>> {
        let mut map = self.turn_slots.lock().ok()?;
        let slot = map.entry(persona_id.to_string()).or_default();
        if !slot.running {
            slot.running = true;
            let (tx, rx) = oneshot::channel();
            slot.cancel_tx = Some(tx);
            Some(rx)
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(crate) fn test_release_running_slot(&self, persona_id: &str) -> Vec<TeamTriggerRecord> {
        let mut map = self.turn_slots.lock().unwrap();
        if let Some(slot) = map.get_mut(persona_id) {
            slot.running = false;
            slot.cancel_tx = None;
            slot.queue.drain(..).collect()
        } else {
            Vec::new()
        }
    }

    fn is_persona_running(&self, persona_id: &str) -> bool {
        self.turn_slots
            .lock()
            .map(|map| map.get(persona_id).map(|s| s.running).unwrap_or(false))
            .unwrap_or(false)
    }

    pub fn resolve_reply_persona(
        &self,
        db: &Database,
        requested_persona_id: Option<&str>,
        text: &str,
    ) -> Option<TeamPersonaRecord> {
        let personas = team_db::list_personas(db).ok()?;
        if personas.is_empty() {
            return None;
        }

        if let Some(req_id) = requested_persona_id
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
        {
            if let Some(found) = personas.iter().find(|p| p.id == req_id) {
                return Some(found.clone());
            }
        }

        crate::team::router::pick_best_persona(&personas, text).cloned()
    }

    pub async fn gather_context(
        &self,
        state: &AppState,
        persona: &TeamPersonaRecord,
    ) -> RunnerContext {
        let wants_chats = persona
            .sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case("chats"));

        let recent_outcomes = if wants_chats {
            team_db::list_chat_outcomes(&state.db)
                .unwrap_or_default()
                .into_iter()
                .take(12)
                .collect()
        } else {
            Vec::new()
        };

        let recent_chats = if wants_chats {
            state
                .db
                .list_chats()
                .unwrap_or_default()
                .into_iter()
                .filter(|c| !c.archived)
                .take(12)
                .collect()
        } else {
            Vec::new()
        };

        let all_messages = team_db::list_messages(&state.db).unwrap_or_default();
        let scoped_messages = runtime::filter_messages_for_persona(all_messages, &persona.id);
        let recent_messages: Vec<TeamMessageRecord> = scoped_messages
            .into_iter()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        let existing_ref_codes = team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();

        let wants_work = persona
            .sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case("work"));
        let active_work_items = if wants_work {
            crate::work::list_work_items(&state.db, None, None, false, None).unwrap_or_default()
        } else {
            Vec::new()
        };
        let in_flight_linear_keys: HashSet<String> = active_work_items
            .iter()
            .flat_map(|w| w.linear_keys.iter().map(|k| k.trim().to_uppercase()))
            .collect();

        let wants_linear = persona
            .sources
            .iter()
            .any(|s| s.eq_ignore_ascii_case("linear"));

        let open_linear_issues = if wants_linear {
            let settings = state.db.get_settings().unwrap_or_default();
            if ExternalIntegrations::linear_api_key(&settings).is_some() {
                match tokio::time::timeout(
                    Duration::from_secs(6),
                    state.external.list_linear_issues(None, None, &settings),
                )
                .await
                {
                    Ok(Ok(issues)) => issues
                        .into_iter()
                        .filter(|issue| {
                            let st = issue.status.to_lowercase();
                            let closed = st.contains("done")
                                || st.contains("cancel")
                                || st.contains("duplicate")
                                || st.contains("completed");
                            let key = issue.identifier.trim().to_uppercase();
                            !closed
                                && !existing_ref_codes.contains(&key)
                                && !in_flight_linear_keys.contains(&key)
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };

        RunnerContext {
            recent_outcomes,
            recent_chats,
            recent_messages,
            existing_ref_codes,
            open_linear_issues,
            active_work_items,
        }
    }

    pub async fn synthesize(
        &self,
        persona: &TeamPersonaRecord,
        ctx: &RunnerContext,
        user_prompt: Option<&str>,
    ) -> PersonaOutput {
        if self.allow_external_llm {
            if let Some(llm_out) = self.try_llm_synthesize(persona, ctx, user_prompt).await {
                return llm_out;
            }
        }
        synthesize_deterministic(persona, ctx, user_prompt)
    }

    /// Triggers an immediate background proactive check for a single persona.
    /// For `acp` and `cursor` personas, routes through the unified trigger/turn engine.
    /// For `llm` personas, executes the proactive check directly.
    pub async fn trigger_persona_check(
        &self,
        state: AppState,
        persona_id: String,
        is_manual: bool,
    ) -> Result<bool, String> {
        let Some(persona) = team_db::get_persona(&state.db, &persona_id)? else {
            return Err(format!("Persona '{persona_id}' not found"));
        };

        let use_agent_runtime = persona.runtime != "llm"
            || (self.allow_external_llm && runtime::resolve_default_acp_agent_id(&state).is_some());
        if use_agent_runtime {
            let (source, event) = if is_manual {
                ("manual".to_string(), "Manual check-in".to_string())
            } else {
                ("schedule".to_string(), "Scheduled check-in".to_string())
            };
            let resp = self.enqueue_trigger(state, persona, event, source, None, None)?;
            return Ok(resp.status == "started");
        }

        let Some(guard) = self.try_acquire(&persona_id) else {
            return Ok(false);
        };

        let runner = self.clone();
        tokio::spawn(async move {
            let _guard = guard;
            runner
                .execute_persona_check_inner(state, persona, is_manual)
                .await;
        });

        Ok(true)
    }

    #[cfg(test)]
    pub async fn execute_persona_check(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        is_manual: bool,
    ) {
        let Some(_guard) = self.try_acquire(&persona.id) else {
            return;
        };
        self.execute_persona_check_inner(state, persona, is_manual)
            .await;
    }

    async fn execute_persona_check_inner(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        is_manual: bool,
    ) {
        let persona_id = persona.id.clone();

        if let Ok(Some(updated)) =
            team_db::update_persona_run_state(&state.db, &persona_id, "running", None)
        {
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                    persona: self.hydrate_persona(updated),
                }));
        }
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                persona_id: persona_id.clone(),
                running: true,
                detail: Some(format!("{} is scanning connected sources...", persona.name)),
            }));

        let ctx = self.gather_context(&state, &persona).await;
        let output = self.synthesize(&persona, &ctx, None).await;

        if !output.text.trim().is_empty() && output.text.trim() != "NO_REPLY" {
            // Double-check deduplication right before insert against latest DB state
            let latest_refs =
                team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();
            let card = output
                .action_card
                .filter(|c| !latest_refs.contains(&c.ref_code.trim().to_uppercase()));
            // On scheduled background ticks, avoid spamming cardless "all caught up" notes
            if is_manual || card.is_some() {
                if let Ok(msg) = team_db::create_message(
                    &state.db,
                    "persona",
                    Some(&persona_id),
                    output.text.trim(),
                    card,
                ) {
                    state
                        .events
                        .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
                            message: msg,
                        }));
                }
            }
        }

        let finished_at = Utc::now().to_rfc3339();
        if let Ok(Some(updated)) =
            team_db::finish_persona_run_state(&state.db, &persona_id, &finished_at)
        {
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::PersonaUpdated {
                    persona: self.hydrate_persona(updated),
                }));
        }
        state
            .events
            .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                persona_id,
                running: false,
                detail: None,
            }));
    }

    pub fn spawn_reply_task(
        &self,
        state: AppState,
        persona: TeamPersonaRecord,
        user_text: String,
    ) {
        let use_agent_runtime = persona.runtime != "llm"
            || (self.allow_external_llm && runtime::resolve_default_acp_agent_id(&state).is_some());
        if use_agent_runtime {
            let _ = self.enqueue_trigger(
                state,
                persona,
                user_text,
                "user".to_string(),
                None,
                None,
            );
            return;
        }

        let runner = self.clone();
        tokio::spawn(async move {
            let persona_id = persona.id.clone();
            state
                .events
                .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                    persona_id: persona_id.clone(),
                    running: true,
                    detail: Some(format!("{} is thinking...", persona.name)),
                }));

            let ctx = runner.gather_context(&state, &persona).await;
            let output = runner.synthesize(&persona, &ctx, Some(&user_text)).await;

            let latest_refs =
                team_db::list_existing_card_ref_codes(&state.db).unwrap_or_default();
            let card = output
                .action_card
                .filter(|c| !latest_refs.contains(&c.ref_code.trim().to_uppercase()));

            if !output.text.trim().is_empty() && output.text.trim() != "NO_REPLY" {
                if let Ok(reply_msg) = team_db::create_message(
                    &state.db,
                    "persona",
                    Some(&persona_id),
                    output.text.trim(),
                    card,
                ) {
                    state
                        .events
                        .publish(ServerEvent::Team(TeamWsEvent::MessageCreated {
                            message: reply_msg,
                        }));
                }
            }

            // Avoid clearing the UI's running indicator if a proactive check is still active
            if !runner.is_persona_running(&persona_id) {
                state
                    .events
                    .publish(ServerEvent::Team(TeamWsEvent::RunnerStatus {
                        persona_id,
                        running: false,
                        detail: None,
                    }));
            }
        });
    }

    async fn try_llm_synthesize(
        &self,
        persona: &TeamPersonaRecord,
        ctx: &RunnerContext,
        user_prompt: Option<&str>,
    ) -> Option<PersonaOutput> {
        if cfg!(test) {
            return None;
        }
        let gemini_key = env_non_empty("GEMINI_API_KEY");
        let anthropic_key = env_non_empty("ANTHROPIC_API_KEY");
        if gemini_key.is_none() && anthropic_key.is_none() {
            return None;
        }

        let prompt = build_llm_prompt(persona, ctx, user_prompt);
        let raw = if let Some(key) = gemini_key {
            self.call_gemini(&key, &persona.system_prompt, &prompt).await
        } else if let Some(key) = anthropic_key {
            self.call_anthropic(&key, &persona.system_prompt, &prompt)
                .await
        } else {
            None
        }?;

        parse_llm_output(&raw, persona, ctx)
    }

    async fn call_gemini(&self, api_key: &str, system_prompt: &str, prompt: &str) -> Option<String> {
        let model = env_non_empty("CLANKERS_TEAM_GEMINI_MODEL")
            .unwrap_or_else(|| "gemini-2.5-flash".to_string());
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
        );
        let body = json!({
            "systemInstruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": [{
                "role": "user",
                "parts": [{ "text": prompt }]
            }],
            "generationConfig": {
                "temperature": 0.4,
                "maxOutputTokens": 700,
                "responseMimeType": "application/json"
            }
        });

        let resp = self
            .http
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: serde_json::Value = resp.json().await.ok()?;
        val.pointer("/candidates/0/content/parts/0/text")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }

    async fn call_anthropic(
        &self,
        api_key: &str,
        system_prompt: &str,
        prompt: &str,
    ) -> Option<String> {
        let model = env_non_empty("CLANKERS_TEAM_ANTHROPIC_MODEL")
            .unwrap_or_else(|| "claude-haiku-5-5".to_string());
        let body = json!({
            "model": model,
            "max_tokens": 700,
            "system": system_prompt,
            "messages": [{
                "role": "user",
                "content": prompt
            }]
        });

        let resp = self
            .http
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: serde_json::Value = resp.json().await.ok()?;
        val.pointer("/content/0/text")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    }
    /// Wakes all enabled personas subscribed to `event_kind` (e.g. `chat.completed`, `grok_bot.reply`, `linear.issue`).
    pub fn dispatch_subscribed_event(
        &self,
        state: &AppState,
        event_kind: &str,
        event_summary: String,
        source: String,
        payload: Option<Value>,
        dedupe_prefix: Option<&str>,
        exclude_persona_id: Option<&str>,
    ) {
        let Ok(personas) = team_db::list_personas(&state.db) else {
            return;
        };
        for persona in personas {
            if !persona.enabled {
                continue;
            }
            if exclude_persona_id == Some(persona.id.as_str()) {
                continue;
            }
            if !persona
                .event_subscriptions
                .iter()
                .any(|sub| sub.eq_ignore_ascii_case(event_kind))
            {
                continue;
            }
            if !self.check_and_record_trigger_rate(&persona.id) {
                continue;
            }
            let dedupe_key = dedupe_prefix.map(|prefix| format!("{prefix}:{}", persona.id));
            let _ = self.enqueue_trigger(
                state.clone(),
                persona,
                event_summary.clone(),
                source.clone(),
                payload.clone(),
                dedupe_key,
            );
        }
    }

    /// Polls Linear for open issues assigned to the current viewer that were newly assigned or updated,
    /// persisting snapshots in SQLite and waking enabled personas subscribed to `linear.issue`.
    /// When `force_surface_assigned` is true (e.g. manual "Scan Linear now" from Inbox), surfaces up to
    /// 5 open issues assigned to the viewer even if they were already baselined.
    pub async fn poll_linear_issue_changes(
        &self,
        state: &AppState,
        force_surface_assigned: bool,
    ) -> Result<usize, String> {
        let personas = team_db::list_personas(&state.db)?;
        let has_subscriber = personas.iter().any(|p| {
            p.enabled
                && p.event_subscriptions
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case("linear.issue"))
        });
        if !has_subscriber {
            return Ok(0);
        }

        let settings = state.db.get_settings().unwrap_or_default();
        if ExternalIntegrations::linear_api_key(&settings).is_none() {
            return Ok(0);
        }

        let (viewer, issues) = state
            .external
            .list_linear_issues_with_viewer(None, None, &settings)
            .await?;

        let seen = team_db::list_linear_issue_snapshots(&state.db)?;
        let is_first_sync = seen.is_empty();

        let mut snapshots = Vec::with_capacity(issues.len());
        let mut events_to_dispatch: Vec<(String, String, Value, String)> = Vec::new();
        let scan_nonce = if force_surface_assigned {
            Some(Utc::now().timestamp())
        } else {
            None
        };

        for issue in &issues {
            snapshots.push(team_db::LinearIssueSnapshot {
                issue_id: issue.id.clone(),
                identifier: issue.identifier.clone(),
                updated_at: issue.updated_at.clone(),
                status: issue.status.clone(),
                assignee_id: issue.assignee_id.clone(),
            });

            if !is_linear_issue_open(issue) {
                continue;
            }
            let assigned_to_me = is_linear_issue_assigned_to_viewer(issue, viewer.as_ref());
            if !assigned_to_me {
                continue;
            }

            let change_type = if force_surface_assigned {
                Some("assigned_to_me")
            } else if is_first_sync {
                // Baseline on first background sync so startup does not flood old tickets.
                None
            } else {
                match seen.get(&issue.id) {
                    None => Some("assigned_to_me"),
                    Some(prev) if prev.assignee_id != issue.assignee_id => Some("assigned_to_me"),
                    Some(prev)
                        if prev.updated_at != issue.updated_at || prev.status != issue.status =>
                    {
                        Some("updated")
                    }
                    Some(_) => None,
                }
            };

            let Some(change) = change_type else {
                continue;
            };

            let desc_excerpt: String = issue.description.chars().take(1200).collect();
            let latest_comment = issue.comments.last().map(|c| {
                json!({
                    "author": c.author,
                    "body": c.body.chars().take(500).collect::<String>(),
                    "created_at": c.created_at,
                })
            });
            let payload = json!({
                "id": issue.id,
                "identifier": issue.identifier,
                "title": issue.title,
                "status": issue.status,
                "priority": issue.priority,
                "assignee": issue.assignee,
                "assigned_to_me": assigned_to_me,
                "change_type": change,
                "url": issue.url,
                "updated_at": issue.updated_at,
                "labels": issue.labels,
                "description": desc_excerpt,
                "latest_comment": latest_comment,
            });
            let summary = format!(
                "Linear {} ({}) — {} [{}]",
                issue.identifier, change, issue.title, issue.status
            );
            let dedupe_prefix = match scan_nonce {
                Some(ts) => format!("linear-scan:{}:{ts}", issue.id),
                None => format!("linear-issue:{}:{}", issue.id, issue.updated_at),
            };
            events_to_dispatch.push((summary, "linear".to_string(), payload, dedupe_prefix));

            if force_surface_assigned && events_to_dispatch.len() >= 5 {
                break;
            }
        }

        team_db::upsert_linear_issue_snapshots(&state.db, &snapshots)?;

        let dispatched = events_to_dispatch.len();
        for (summary, source, payload, dedupe_prefix) in events_to_dispatch {
            self.dispatch_subscribed_event(
                state,
                "linear.issue",
                summary,
                source,
                Some(payload),
                Some(&dedupe_prefix),
                None,
            );
        }

        Ok(dispatched)
    }
}

fn is_linear_issue_open(issue: &LinearIssue) -> bool {
    let lower = issue.status.to_ascii_lowercase();
    !(lower.contains("done")
        || lower.contains("completed")
        || lower.contains("canceled")
        || lower.contains("cancelled")
        || lower.contains("duplicate"))
}

fn is_linear_issue_assigned_to_viewer(
    issue: &LinearIssue,
    viewer: Option<&LinearViewer>,
) -> bool {
    let Some(v) = viewer else {
        return !issue.assignee.trim().is_empty()
            && !issue.assignee.eq_ignore_ascii_case("unassigned");
    };
    if let Some(ref aid) = issue.assignee_id {
        if !v.id.is_empty() && aid == &v.id {
            return true;
        }
    }
    if let (Some(ref a_email), Some(ref v_email)) = (&issue.assignee_email, &v.email) {
        if !v_email.is_empty() && a_email.eq_ignore_ascii_case(v_email) {
            return true;
        }
    }
    !v.name.is_empty() && issue.assignee.trim().eq_ignore_ascii_case(v.name.trim())
}

pub fn is_persona_due(persona: &TeamPersonaRecord, now: DateTime<Utc>) -> bool {
    if !persona.enabled {
        return false;
    }
    if let Some(expr) = persona
        .cron_expr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return crate::team::cron::is_cron_due(expr, persona.last_run_at.as_deref(), now);
    }
    if persona.schedule_minutes <= 0 {
        return false;
    }
    let Some(ref last_run) = persona.last_run_at else {
        return true;
    };
    match DateTime::parse_from_rfc3339(last_run) {
        Ok(dt) => {
            let elapsed = now.signed_duration_since(dt.with_timezone(&Utc));
            elapsed >= ChronoDuration::minutes(persona.schedule_minutes)
        }
        Err(_) => true,
    }
}

pub fn spawn_scheduler(state: AppState) -> tokio::task::JoinHandle<()> {
    // Reconcile any triggers/personas left in queued/running state by a prior backend process
    // BEFORE syncing workspaces or accepting new triggers so dedupe keys are never wedged.
    if let Err(e) = team_db::reconcile_stale_state_on_boot(&state.db) {
        eprintln!("Warning: failed to reconcile stale team state on boot: {e}");
    }

    // Synchronously mint automation tokens and sync all persona workspaces at boot
    // BEFORE the ticker starts or requests arrive.
    state.team.sync_all_workspaces(&state);

    tokio::spawn(async move {
        // Tick every 30s so a slow tick never skips a 1-minute cron boundary.
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        // Consume the immediate first tick so startup does not stampede checks at t=0.
        ticker.tick().await;
        let mut tick_count: u64 = 0;
        loop {
            ticker.tick().await;
            tick_count = tick_count.wrapping_add(1);
            state.team.set_last_tick_now().await;
            let now = Utc::now();
            if let Ok(personas) = team_db::list_personas(&state.db) {
                for persona in personas {
                    if is_persona_due(&persona, now) {
                        let _ = state
                            .team
                            .trigger_persona_check(state.clone(), persona.id, false)
                            .await;
                    }
                }
            }
            // Poll Linear for issue changes on tick 1 (baseline) and every 2 minutes thereafter.
            if tick_count == 1 || tick_count % 4 == 0 {
                if let Err(e) = state.team.poll_linear_issue_changes(&state, false).await {
                    eprintln!("Warning: Linear issue poll failed: {e}");
                }
            }
        }
    })
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    haystack
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .any(|tok| tok == needle)
}

fn contains_any_word(haystack: &str, words: &[&str]) -> bool {
    words.iter().any(|w| contains_word(haystack, w))
}

fn build_llm_prompt(
    persona: &TeamPersonaRecord,
    ctx: &RunnerContext,
    user_prompt: Option<&str>,
) -> String {
    let mut sections = Vec::new();
    sections.push(format!(
        "You are {} ({}). Respond ONLY with valid JSON matching:\n{{\"text\": string, \"action_card\": null | {{\"kind\": \"linear\"|\"pr\"|\"qa\"|\"chat\", \"ref_code\": string, \"title\": string, \"summary\": string, \"tags\": string[], \"suggested_prompt\": string, \"url\": string|null}}}}",
        persona.name, persona.role
    ));

    if !ctx.existing_ref_codes.is_empty() {
        let mut existing: Vec<&String> = ctx.existing_ref_codes.iter().collect();
        existing.sort();
        sections.push(format!(
            "Already-suggested ref_codes (NEVER repeat any of these in action_card.ref_code): {}",
            existing
                .into_iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    if !ctx.active_work_items.is_empty() {
        let work_text: Vec<String> = ctx
            .active_work_items
            .iter()
            .take(15)
            .map(|w| {
                let keys = if w.linear_keys.is_empty() {
                    "ticketless".to_string()
                } else {
                    w.linear_keys.join(",")
                };
                let areas = if w.areas.is_empty() {
                    String::new()
                } else {
                    format!(" areas=[{}]", w.areas.join(", "))
                };
                format!(
                    "- {} [{} | {}] \"{}\"{} — {}",
                    w.id,
                    w.status,
                    keys,
                    w.title,
                    areas,
                    w.summary
                )
            })
            .collect();
        sections.push(format!(
            "Active Work Board items in flight (do NOT suggest Linear tickets already in flight, and flag/avoid tickets that overlap with ticketless work below):\n{}",
            work_text.join("\n")
        ));
    }

    if !ctx.open_linear_issues.is_empty() {
        let issues_text: Vec<String> = ctx
            .open_linear_issues
            .iter()
            .take(10)
            .map(|i| {
                format!(
                    "- {} [{} | {}] {} (labels: {}) url={}",
                    i.identifier,
                    i.status,
                    i.priority,
                    i.title,
                    i.labels.join(","),
                    i.url
                )
            })
            .collect();
        sections.push(format!(
            "Open Linear issues (not yet suggested):\n{}",
            issues_text.join("\n")
        ));
    }

    if !ctx.recent_outcomes.is_empty() {
        let outcomes_text: Vec<String> = ctx
            .recent_outcomes
            .iter()
            .take(8)
            .map(|o| {
                format!(
                    "- chat={} status={} title=\"{}\" project={} summary={}",
                    o.chat_id,
                    o.status,
                    o.title,
                    o.project_name.as_deref().unwrap_or("none"),
                    o.summary.as_deref().unwrap_or("")
                )
            })
            .collect();
        sections.push(format!(
            "Recent Clankers chat outcomes:\n{}",
            outcomes_text.join("\n")
        ));
    }

    if !ctx.recent_chats.is_empty() {
        let chats_text: Vec<String> = ctx
            .recent_chats
            .iter()
            .take(6)
            .map(|c| format!("- {} ({}): {}", c.id, c.title, c.last_message_preview))
            .collect();
        sections.push(format!("Recent local chats:\n{}", chats_text.join("\n")));
    }

    if !ctx.recent_messages.is_empty() {
        let msgs_text: Vec<String> = ctx
            .recent_messages
            .iter()
            .rev()
            .take(5)
            .rev()
            .map(|m| {
                format!(
                    "- {}: {}",
                    m.persona_id.as_deref().unwrap_or(&m.author_kind),
                    truncate_chars(&m.text, 120)
                )
            })
            .collect();
        sections.push(format!(
            "Recent team feed messages:\n{}",
            msgs_text.join("\n")
        ));
    }

    if let Some(user_msg) = user_prompt {
        sections.push(format!(
            "The user just messaged the team: \"{}\"\nReply concisely (1-3 sentences) in character. Include an action_card only if suggesting a concrete, non-duplicate coding/QA/review task.",
            user_msg
        ));
    } else {
        sections.push(
            "Run a proactive check. Surface ONE high-value, non-duplicate action_card from the Linear issues or recent chats above, or set action_card to null if nothing new warrants a card.".to_string(),
        );
    }

    sections.join("\n\n")
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest
            .split_once('\n')
            .map(|(_, body)| body)
            .unwrap_or(rest);
        after_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim()
    } else {
        trimmed
    }
}

fn sanitize_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn parse_llm_output(
    raw: &str,
    persona: &TeamPersonaRecord,
    ctx: &RunnerContext,
) -> Option<PersonaOutput> {
    let cleaned = strip_code_fences(raw);
    let parsed: LlmResponsePayload = serde_json::from_str(cleaned).ok()?;
    let text = parsed.text.trim().to_string();
    if text.is_empty() {
        return None;
    }

    let action_card = parsed.action_card.and_then(|c| {
        let ref_code = c.ref_code.trim().to_string();
        if ref_code.is_empty() || ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            return None;
        }
        let kind = match c.kind.trim().to_lowercase().as_str() {
            "linear" => "linear",
            "pr" => "pr",
            "qa" => "qa",
            _ => "chat",
        }
        .to_string();

        let matched_issue = ctx
            .open_linear_issues
            .iter()
            .find(|i| i.identifier.eq_ignore_ascii_case(&ref_code));

        let url = c
            .url
            .and_then(|u| sanitize_http_url(&u))
            .or_else(|| {
                matched_issue
                    .map(|i| i.url.as_str())
                    .and_then(sanitize_http_url)
            });

        let suggested_prompt = if c.suggested_prompt.trim().is_empty() {
            format!(
                "Let's work on {}: {} — {}",
                ref_code,
                c.title.trim(),
                c.summary.trim()
            )
        } else {
            c.suggested_prompt.trim().to_string()
        };

        let ctx_kind = if kind == "linear" { "linear" } else { "custom" };
        let context_item = AttachedContextItem {
            id: format!("team:{}:{}", kind, ref_code),
            kind: ctx_kind.to_string(),
            ref_id: ref_code.clone(),
            title: format!("{} {}", ref_code, c.title.trim()),
            subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
            url: url.clone(),
            snippet: format!("{}: {}\n{}", ref_code, c.title.trim(), c.summary.trim()),
            metadata: None,
        };

        Some(NewActionCard {
            id: None,
            kind,
            ref_code,
            title: c.title.trim().to_string(),
            summary: c.summary.trim().to_string(),
            tags: c.tags,
            suggested_prompt,
            context_item: Some(context_item),
            url,
            ..Default::default()
        })
    });

    Some(PersonaOutput { text, action_card })
}

fn persona_archetype(persona: &TeamPersonaRecord) -> &'static str {
    let id = persona.id.to_lowercase();
    let role = persona.role.to_lowercase();
    if id == "qa" || role.contains("qa") || role.contains("quality") || role.contains("test") {
        "qa"
    } else if id == "eng"
        || role.contains("tech")
        || role.contains("eng")
        || role.contains("lead")
        || role.contains("arch")
        || role.contains("dev")
    {
        "eng"
    } else if id == "pm" || role.contains("pm") || role.contains("product") {
        "pm"
    } else {
        "custom"
    }
}

fn pick_best_linear_issue<'a>(
    persona: &TeamPersonaRecord,
    issues: &'a [LinearIssue],
) -> Option<&'a LinearIssue> {
    if issues.is_empty() {
        return None;
    }
    let archetype = persona_archetype(persona);
    issues.iter().max_by_key(|issue| {
        let mut score: i32 = 0;
        let hay = format!(
            "{} {} {} {}",
            issue.title,
            issue.description,
            issue.status,
            issue.labels.join(" ")
        )
        .to_lowercase();
        let prio = issue.priority.to_lowercase();
        if prio.contains("urgent") {
            score += 40;
        } else if prio.contains("high") {
            score += 25;
        } else if prio.contains("medium") {
            score += 10;
        }

        match archetype {
            "qa" => {
                if hay.contains("bug")
                    || hay.contains("qa")
                    || hay.contains("test")
                    || hay.contains("a11y")
                {
                    score += 35;
                }
            }
            "eng" => {
                if hay.contains("backend")
                    || hay.contains("api")
                    || hay.contains("ws")
                    || hay.contains("reliability")
                    || hay.contains("perf")
                    || hay.contains("refactor")
                {
                    score += 35;
                }
            }
            "pm" => {
                if hay.contains("todo")
                    || hay.contains("unblock")
                    || hay.contains("ux")
                    || hay.contains("feature")
                {
                    score += 30;
                }
            }
            _ => {}
        }
        score
    })
}

fn card_from_linear_issue(persona: &TeamPersonaRecord, issue: &LinearIssue) -> NewActionCard {
    let mut tags = issue.labels.clone();
    if tags.is_empty() {
        if !issue.status.trim().is_empty() {
            tags.push(issue.status.clone());
        }
        if !issue.priority.trim().is_empty() && !issue.priority.eq_ignore_ascii_case("no priority") {
            tags.push(issue.priority.clone());
        }
    }
    if tags.is_empty() {
        tags.push("Linear".to_string());
    }
    let summary = if issue.description.trim().is_empty() {
        format!(
            "Status: {} · Priority: {}. Ready to pick up in a focused coding chat.",
            if issue.status.is_empty() {
                "Open"
            } else {
                &issue.status
            },
            if issue.priority.is_empty() {
                "Normal"
            } else {
                &issue.priority
            }
        )
    } else {
        truncate_chars(
            &issue
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            160,
        )
    };

    let suggested_prompt = format!(
        "Let's work on {} ({}): {}\n\nInspect the relevant files, propose a concise plan, implement the fix, and verify with tests.",
        issue.identifier, issue.title, summary
    );

    let url = if issue.url.trim().is_empty() {
        None
    } else {
        Some(issue.url.clone())
    };

    let context_item = AttachedContextItem {
        id: format!("team:linear:{}", issue.identifier),
        kind: "linear".to_string(),
        ref_id: issue.identifier.clone(),
        title: format!("{} {}", issue.identifier, issue.title),
        subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
        url: url.clone(),
        snippet: format!(
            "{}: {}\nStatus: {} | Priority: {}\n{}",
            issue.identifier, issue.title, issue.status, issue.priority, summary
        ),
        metadata: None,
    };

    NewActionCard {
        id: None,
        kind: "linear".to_string(),
        ref_code: issue.identifier.clone(),
        title: issue.title.clone(),
        summary,
        tags,
        suggested_prompt,
        context_item: Some(context_item),
        url,
        ..Default::default()
    }
}

fn short_ref_suffix(raw: &str) -> String {
    let alnum: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase();
    if alnum.len() >= 4 {
        alnum[alnum.len() - 4..].to_string()
    } else if !alnum.is_empty() {
        alnum
    } else {
        Uuid::new_v4().to_string()[..4].to_uppercase()
    }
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

pub fn synthesize_deterministic(
    persona: &TeamPersonaRecord,
    ctx: &RunnerContext,
    user_prompt: Option<&str>,
) -> PersonaOutput {
    let archetype = persona_archetype(persona);

    if let Some(raw_user) = user_prompt {
        let user_text = raw_user.trim();
        let lower = user_text.to_lowercase();

        // Check if user mentioned one of the open Linear issues explicitly
        if let Some(issue) = ctx
            .open_linear_issues
            .iter()
            .find(|i| lower.contains(&i.identifier.to_lowercase()))
        {
            let card = card_from_linear_issue(persona, issue);
            return PersonaOutput {
                text: format!(
                    "Pulled {} (“{}”) from your open Linear queue. I packaged the context into a ready-to-launch card below.",
                    issue.identifier, issue.title
                ),
                action_card: Some(card),
            };
        }

        let asks_for_work = contains_any_word(
            &lower,
            &[
                "next",
                "suggest",
                "triage",
                "linear",
                "issue",
                "issues",
                "backlog",
                "card",
                "check",
                "review",
                "audit",
                "test",
                "fix",
                "investigate",
                "build",
                "work",
                "priority",
                "bug",
            ],
        );

        // If asking for next work / triage and we have an open Linear issue, surface it!
        if asks_for_work {
            if let Some(issue) = pick_best_linear_issue(persona, &ctx.open_linear_issues) {
                let card = card_from_linear_issue(persona, issue);
                let text = match archetype {
                    "qa" => format!(
                        "Based on your note, {} looks like the most important item to verify next from Linear.",
                        issue.identifier
                    ),
                    "eng" => format!(
                        "For that area, {} from your Linear queue stands out as the highest-leverage technical task to tackle next.",
                        issue.identifier
                    ),
                    _ => format!(
                        "Good timing — {} in Linear matches well and is unblocked. Here's a ready-to-start card.",
                        issue.identifier
                    ),
                };
                return PersonaOutput {
                    text,
                    action_card: Some(card),
                };
            }
        }

        let snippet = truncate_chars(user_text, 80);
        let outcome_note = ctx
            .recent_outcomes
            .first()
            .map(|o| {
                format!(
                    " (keeping recent chat “{}” [{}] in mind)",
                    truncate_chars(&o.title, 40),
                    o.status
                )
            })
            .unwrap_or_default();

        if asks_for_work {
            let (kind, prefix, tag) = match archetype {
                "qa" => ("qa", "QA", "Verification"),
                "eng" => ("pr", "ENG", "Engineering"),
                "pm" => ("chat", "PLAN", "Scoped"),
                _ => ("chat", "TASK", persona.role.as_str()),
            };
            let mut ref_code = format!(
                "{}-{}",
                prefix,
                &Uuid::new_v4().to_string()[..4].to_uppercase()
            );
            while ctx.existing_ref_codes.contains(&ref_code) {
                ref_code = format!(
                    "{}-{}",
                    prefix,
                    &Uuid::new_v4().to_string()[..4].to_uppercase()
                );
            }
            let title = truncate_chars(user_text, 68);
            let summary = format!(
                "Focused task scoped by {} ({}) from your request{}.",
                persona.name, persona.role, outcome_note
            );
            let suggested_prompt = format!(
                "{}: {}\n\nWork through this step by step, verify changes locally, and summarize the outcome.",
                ref_code, user_text
            );
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.clone(),
                title: title.clone(),
                summary: summary.clone(),
                tags: vec![tag.to_string(), "Requested".to_string()],
                suggested_prompt,
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.clone(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Requested via {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {user_text}"),
                    metadata: None,
                }),
                ..Default::default()
            };
            let text = match archetype {
                "qa" => format!(
                    "On it — I framed a verification pass for “{snippet}”{outcome_note}. Click Start Chat when you want to run it locally."
                ),
                "eng" => format!(
                    "Makes sense — I scoped an engineering follow-up for “{snippet}”{outcome_note}. Launch the card below to dive in."
                ),
                _ => format!(
                    "Got it — I turned “{snippet}” into a scoped action card{outcome_note} so you can kick off a focused local chat."
                ),
            };
            return PersonaOutput {
                text,
                action_card: Some(card),
            };
        }

        let text = match archetype {
            "qa" => format!(
                "Noted on “{snippet}”{outcome_note}. Let me know if you want me to spin up a QA verification card or run a check across recent chats."
            ),
            "eng" => format!(
                "Tracked “{snippet}”{outcome_note}. Mention a Linear ID or ask me to review/fix a specific area whenever you want a ready-to-launch card."
            ),
            _ => format!(
                "Got it — keeping “{snippet}” on my radar{outcome_note}. Ask me what to tackle next or hit Run Check anytime to scan for new work."
            ),
        };
        return PersonaOutput {
            text,
            action_card: None,
        };
    }

    // Proactive check flow:
    // 1. Real open, un-suggested Linear issue
    if let Some(issue) = pick_best_linear_issue(persona, &ctx.open_linear_issues) {
        let card = card_from_linear_issue(persona, issue);
        let text = match archetype {
            "qa" => format!(
                "Scanned Linear and flagged {} (“{}”) — worth a targeted verification pass before it slips.",
                issue.identifier, issue.title
            ),
            "eng" => format!(
                "Checked your open Linear queue and spotted {} (“{}”). Clean technical scope to tackle in a local coding session.",
                issue.identifier, issue.title
            ),
            _ => format!(
                "Linear check complete: {} (“{}”) is open and ready to move forward.",
                issue.identifier, issue.title
            ),
        };
        return PersonaOutput {
            text,
            action_card: Some(card),
        };
    }

    // 2. Recent chat outcomes not yet carded
    for outcome in &ctx.recent_outcomes {
        let suffix = short_ref_suffix(&outcome.chat_id);
        let (kind, ref_code, title, summary, prompt_prefix, tags) = match archetype {
            "qa" => (
                "qa",
                format!("QA-{suffix}"),
                format!("Verify changes from: {}", truncate_chars(&outcome.title, 52)),
                format!(
                    "Chat status is '{}'{}. Run a quick regression, edge-case, and accessibility verification pass.",
                    outcome.status,
                    outcome
                        .project_name
                        .as_deref()
                        .map(|p| format!(" in {p}"))
                        .unwrap_or_default()
                ),
                "Run a focused QA & accessibility verification pass for the recent work in",
                vec!["Regression".to_string(), "QA".to_string()],
            ),
            "eng" => (
                "pr",
                format!("REV-{suffix}"),
                format!("Review & harden: {}", truncate_chars(&outcome.title, 52)),
                format!(
                    "Follow up on '{}' ({}) — review diff quality, error handling, and test coverage.",
                    truncate_chars(&outcome.title, 48),
                    outcome.status
                ),
                "Review the recent changes and harden error handling/tests for",
                vec!["Review".to_string(), "Reliability".to_string()],
            ),
            _ => (
                "chat",
                format!("NEXT-{suffix}"),
                format!("Follow up on: {}", truncate_chars(&outcome.title, 52)),
                format!(
                    "Recent session '{}' is marked '{}'. Capture next steps or unblock remaining follow-ups.",
                    truncate_chars(&outcome.title, 48),
                    outcome.status
                ),
                "Review progress and scope the next concrete step following",
                vec!["Follow-up".to_string(), outcome.status.clone()],
            ),
        };

        if !ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            let suggested_prompt = format!(
                "{} “{}” (chat {}).{}",
                prompt_prefix,
                outcome.title,
                outcome.chat_id,
                outcome
                    .summary
                    .as_deref()
                    .map(|s| format!("\n\nLatest summary: {s}"))
                    .unwrap_or_default()
            );
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.clone(),
                title: title.clone(),
                summary: summary.clone(),
                tags,
                suggested_prompt,
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.clone(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {summary}"),
                    metadata: None,
                }),
                ..Default::default()
            };
            return PersonaOutput {
                text: format!(
                    "Reviewed recent chat outcomes — “{}” ({}) looks ready for a {} follow-up.",
                    truncate_chars(&outcome.title, 48),
                    outcome.status,
                    persona.role
                ),
                action_card: Some(card),
            };
        }
    }

    // 3. Recent local chats not yet carded
    for chat in &ctx.recent_chats {
        let suffix = short_ref_suffix(&chat.id);
        let prefix = match archetype {
            "qa" => "QA",
            "eng" => "REV",
            _ => "CHAT",
        };
        let ref_code = format!("{prefix}-{suffix}");
        if !ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            let kind = match archetype {
                "qa" => "qa",
                "eng" => "pr",
                _ => "chat",
            };
            let title = format!("Follow-up check: {}", truncate_chars(&chat.title, 50));
            let summary = if chat.last_message_preview.trim().is_empty() {
                "Revisit this active local thread to wrap up loose ends or add tests.".to_string()
            } else {
                format!(
                    "Latest activity: {}",
                    truncate_chars(&chat.last_message_preview, 120)
                )
            };
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.clone(),
                title: title.clone(),
                summary: summary.clone(),
                tags: vec![persona.role.clone(), "Local Chat".to_string()],
                suggested_prompt: format!(
                    "Follow up on local chat “{}” ({}): verify remaining tasks, clean up edge cases, and run tests.",
                    chat.title, chat.id
                ),
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.clone(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {summary}"),
                    metadata: None,
                }),
                ..Default::default()
            };
            return PersonaOutput {
                text: format!(
                    "Checked your recent local threads — “{}” could use a quick {} pass.",
                    truncate_chars(&chat.title, 48),
                    persona.role
                ),
                action_card: Some(card),
            };
        }
    }

    // 4. Role-appropriate curated backlog ideas (strictly deduplicated by ref_code)
    let curated: Vec<(&str, &str, &str, &str, Vec<&str>, &str)> = match archetype {
        "pm" => vec![
            (
                "linear",
                "PM-101",
                "Triage open backlog & flag quick wins",
                "Connect a Linear API key or review recent local chats to turn loose threads into prioritized deliverables.",
                vec!["Triage", "Quick win"],
                "Help me review my current backlog and recent work to pick the top 3 concrete deliverables for today.",
            ),
            (
                "chat",
                "PM-102",
                "Draft release notes for recent changes",
                "Summarize recent merged commits and completed chats into crisp user-facing release notes.",
                vec!["Docs", "Release"],
                "Inspect git log for the last 20 commits and draft concise, user-facing release notes.",
            ),
        ],
        "eng" => vec![
            (
                "pr",
                "ENG-201",
                "Audit backend error paths & timeouts",
                "Check external HTTP calls and WebSocket handlers for bounded timeouts and clean reconnect recovery.",
                vec!["Reliability", "Backend"],
                "Audit backend HTTP requests and WebSocket lifecycle handlers for missing timeouts or unhandled error paths.",
            ),
            (
                "pr",
                "ENG-202",
                "Verify test coverage on critical API routes",
                "Ensure new endpoints have integration tests covering happy paths, invalid payloads, and auth guards.",
                vec!["Testing", "API"],
                "Review backend API route tests and add missing coverage for edge cases and auth boundaries.",
            ),
        ],
        "qa" => vec![
            (
                "qa",
                "QA-201",
                "Smoke-test keyboard navigation across workspace",
                "Verify Tab order, Escape dismissal, and screen-reader labels across sidebar, composer, and right rail.",
                vec!["A11y", "Keyboard"],
                "Run a keyboard navigation and ARIA semantics pass across the main workspace layout and fix any gaps.",
            ),
            (
                "qa",
                "QA-202",
                "Check offline & reconnect UX resilience",
                "Verify error banners, retry actions, and loading indicators behave cleanly when the backend restarts.",
                vec!["Resilience", "UX"],
                "Verify how the UI handles temporary backend disconnects and ensure retry/error states are clear and accessible.",
            ),
        ],
        _ => vec![(
            "chat",
            "TEAM-101",
            "Run a focused workspace health check",
            "Review recent activity and identify the highest-impact follow-up for this role.",
            vec!["Check-in"],
            "Review recent repository changes and suggest the highest-leverage next step.",
        )],
    };

    for (kind, ref_code, title, summary, tags, suggested_prompt) in curated {
        if !ctx.existing_ref_codes.contains(&ref_code.to_uppercase()) {
            let card = NewActionCard {
                id: None,
                kind: kind.to_string(),
                ref_code: ref_code.to_string(),
                title: title.to_string(),
                summary: summary.to_string(),
                tags: tags.into_iter().map(str::to_string).collect(),
                suggested_prompt: suggested_prompt.to_string(),
                context_item: Some(AttachedContextItem {
                    id: format!("team:{kind}:{ref_code}"),
                    kind: "custom".to_string(),
                    ref_id: ref_code.to_string(),
                    title: format!("{ref_code} {title}"),
                    subtitle: format!("Suggested by {} ({})", persona.name, persona.role),
                    url: None,
                    snippet: format!("{ref_code}: {summary}"),
                    metadata: None,
                }),
                ..Default::default()
            };
            return PersonaOutput {
                text: format!(
                    "Finished a quick check — no new Linear items yet, so I queued a high-leverage {} pass below.",
                    persona.role
                ),
                action_card: Some(card),
            };
        }
    }

    // 5. Everything already surfaced — do NOT emit a duplicate card
    PersonaOutput {
        text: format!(
            "Checked your connected sources — everything actionable is already queued in the feed ({} tracked cards, {} recent chat outcomes). No duplicate suggestions added.",
            ctx.existing_ref_codes.len(),
            ctx.recent_outcomes.len()
        ),
        action_card: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_registry::AgentRegistry;

    fn sample_persona_record(id: &str, name: &str, role: &str) -> TeamPersonaRecord {
        TeamPersonaRecord {
            id: id.into(),
            name: name.into(),
            role: role.into(),
            initials: "MY".into(),
            accent: "#5e6ad2".into(),
            status: "online".into(),
            system_prompt: String::new(),
            enabled: true,
            schedule_minutes: 30,
            sources: vec!["linear".into()],
            last_run_at: None,
            is_builtin: true,
            runtime: "llm".into(),
            agent_id: None,
            model: None,
            workspace_dir: String::new(),
            avatar: Some(crate::team::models::default_persona_avatar(id).into()),
            last_error: None,
            cron_expr: None,
            event_subscriptions: vec![],
            routing_mode: "auto".into(),
        }
    }

    #[test]
    fn test_is_persona_due_scheduling() {
        let now = Utc::now();
        let mut p = sample_persona_record("pm", "Maya", "PM");
        assert!(is_persona_due(&p, now));

        p.last_run_at = Some((now - ChronoDuration::minutes(10)).to_rfc3339());
        assert!(!is_persona_due(&p, now));

        p.last_run_at = Some((now - ChronoDuration::minutes(31)).to_rfc3339());
        assert!(is_persona_due(&p, now));

        p.enabled = false;
        assert!(!is_persona_due(&p, now));

        p.enabled = true;
        p.schedule_minutes = 0;
        assert!(!is_persona_due(&p, now));
    }

    fn create_test_persona(db: &Database, name: &str, role: &str, schedule_minutes: i64) -> TeamPersonaRecord {
        team_db::create_persona(
            db,
            crate::team::models::CreatePersonaReq {
                name: name.into(),
                role: role.into(),
                system_prompt: format!("You are {name} ({role})."),
                enabled: Some(true),
                schedule_minutes: Some(schedule_minutes),
                sources: Some(vec!["linear".into(), "chats".into()]),
                ..Default::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn test_resolve_reply_persona_routing() {
        let db = Database::open_in_memory().unwrap();
        let runner = TeamRunner::new();

        // Empty team returns None
        assert!(runner.resolve_reply_persona(&db, None, "hello").is_none());

        let pm = create_test_persona(&db, "Maya", "PM", 30);
        let eng = create_test_persona(&db, "Devon", "Tech Lead", 60);
        let qa = create_test_persona(&db, "Sora", "QA", 0);

        assert_eq!(
            runner
                .resolve_reply_persona(&db, Some(&qa.id), "hello")
                .unwrap()
                .id,
            qa.id
        );
        assert_eq!(
            runner
                .resolve_reply_persona(&db, None, &format!("@{} check ws", eng.id))
                .unwrap()
                .id,
            eng.id
        );
        assert_eq!(
            runner
                .resolve_reply_persona(&db, None, "Hey Sora can you test this?")
                .unwrap()
                .id,
            qa.id
        );
        assert_eq!(
            runner
                .resolve_reply_persona(&db, None, "general status update")
                .unwrap()
                .id,
            pm.id
        );
    }

    #[tokio::test]
    async fn test_proactive_check_deduplicates_cards_and_uses_linear_stub() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = db.get_settings().unwrap();
        settings.linear_api_key = "lin_test_key".into();
        db.save_settings(&settings).unwrap();

        let agents = AgentRegistry::open_in_temp().unwrap();
        let (ext, stub_handle) =
            crate::external_integrations::test_stub::spawn_external_api_stub().await;
        let mut state = AppState::new(db, agents, 0);
        state.external = ext;

        let pm = create_test_persona(&state.db, "Maya", "PM", 30);

        // Run PM check multiple times: every generated card ref_code must be strictly unique
        for _ in 0..5 {
            state
                .team
                .execute_persona_check(state.clone(), pm.clone(), true)
                .await;
        }

        let msgs = team_db::list_messages(&state.db).unwrap();
        let mut seen_refs = HashSet::new();
        for msg in &msgs {
            if let Some(ref card) = msg.action_card {
                let norm = card.ref_code.to_uppercase();
                assert!(
                    seen_refs.insert(norm.clone()),
                    "duplicate ref_code detected: {norm}"
                );
            }
        }
        assert!(
            seen_refs
                .iter()
                .any(|r| r.starts_with("ENG-") && r != "ENG-142" && r != "ENG-156"),
            "expected proactive check to pull a live Linear issue from stub; got {:?}",
            seen_refs
        );

        // Scheduled check (is_manual = false) when nothing new exists must NOT spam feed
        let count_before_sched = team_db::list_messages(&state.db).unwrap().len();
        state
            .team
            .execute_persona_check(state.clone(), pm.clone(), false)
            .await;
        assert_eq!(
            team_db::list_messages(&state.db).unwrap().len(),
            count_before_sched,
            "scheduled run with no new card should not post a status-only message"
        );

        let updated_pm = team_db::get_persona(&state.db, &pm.id).unwrap().unwrap();
        assert!(updated_pm.last_run_at.is_some());
        assert_ne!(updated_pm.status, "running");

        stub_handle.abort();
    }

    #[tokio::test]
    async fn test_gather_context_respects_chats_source_opt_out() {
        let db = Database::open_in_memory().unwrap();
        db.create_chat(crate::models::CreateChatReq {
            title: Some("Private Local Secret Chat".into()),
            ..Default::default()
        })
        .unwrap();
        team_db::upsert_chat_outcome(
            &db,
            crate::team::models::UpsertChatOutcomeReq {
                chat_id: "c-priv".into(),
                title: "Private Outcome".into(),
                project_name: None,
                status: "completed".into(),
                summary: Some("secret summary".into()),
                card_id: None,
            },
        )
        .unwrap();

        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 0);

        let mut linear_only = create_test_persona(&state.db, "Maya", "PM", 30);
        linear_only.sources = vec!["linear".to_string()];
        let ctx = state.team.gather_context(&state, &linear_only).await;
        assert!(ctx.recent_chats.is_empty());
        assert!(ctx.recent_outcomes.is_empty());

        linear_only.sources = vec!["chats".to_string()];
        let ctx2 = state.team.gather_context(&state, &linear_only).await;
        assert_eq!(ctx2.recent_chats.len(), 1);
        assert_eq!(ctx2.recent_outcomes.len(), 1);
    }

    #[test]
    fn test_parse_llm_output_sanitizes_non_http_urls() {
        let p = sample_persona_record("pm", "Maya", "PM");
        let ctx = RunnerContext {
            recent_outcomes: vec![],
            recent_chats: vec![],
            recent_messages: vec![],
            existing_ref_codes: HashSet::new(),
            open_linear_issues: vec![],
            active_work_items: vec![],
        };
        let raw = r#"{"text":"Check this","action_card":{"kind":"linear","ref_code":"SEC-1","title":"XSS check","summary":"Ensure URL sanitized","tags":["Sec"],"suggested_prompt":"Fix","url":"javascript:alert(1)"}}"#;
        let out = parse_llm_output(raw, &p, &ctx).unwrap();
        let card = out.action_card.unwrap();
        assert_eq!(card.context_item.unwrap().url, None);

        let raw_ok = r#"{"text":"Check this","action_card":{"kind":"linear","ref_code":"SEC-2","title":"Valid URL","summary":"OK","tags":[],"suggested_prompt":"Fix","url":"https://linear.app/team/issue/SEC-2"}}"#;
        let out_ok = parse_llm_output(raw_ok, &p, &ctx).unwrap();
        assert_eq!(
            out_ok.action_card.unwrap().context_item.unwrap().url.as_deref(),
            Some("https://linear.app/team/issue/SEC-2")
        );
    }

    #[tokio::test]
    async fn test_with_data_dir_and_spawn_scheduler_syncs_workspaces() {
        let tmp_data = env::temp_dir().join(format!("clankers-team-data-{}", Uuid::new_v4()));
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let mut state = AppState::new(db, agents, 47821);
        state.team = TeamRunner::with_data_dir(&tmp_data);
        let pm = create_test_persona(&state.db, "Planner", "PM", 30);

        let handle = spawn_scheduler(state.clone());

        // Immediately after spawn_scheduler returns, workspaces & automation tokens exist
        let pm_ws = tmp_data.join("team/workspaces").join(&pm.id);
        assert!(pm_ws.join("INSTRUCTIONS.md").is_file());
        assert!(pm_ws.join("CLAUDE.md").is_file());
        assert!(pm_ws.join("AGENTS.md").is_file());
        assert!(pm_ws.join("MEMORY.md").is_file());
        assert!(pm_ws.join("automations/README.md").is_file());
        assert!(pm_ws.join(".clankers/env").is_file());
        assert!(pm_ws.join(".clankers/persona.json").is_file());
        assert!(pm_ws.join("bin/trigger").is_file());

        // Automation token in .clankers/env is registered in SessionTokenStore and reused on resync
        let env_before = std::fs::read_to_string(pm_ws.join(".clankers/env")).unwrap();
        let tok_line = env_before
            .lines()
            .find(|l| l.starts_with("CLANKERS_SESSION_TOKEN="))
            .unwrap();
        let tok = tok_line
            .trim_start_matches("CLANKERS_SESSION_TOKEN=")
            .trim_matches('\'');
        let info = state.session_tokens.lookup(tok).expect("automation token must be live");
        assert_eq!(info.chat_id, format!("team-automation:{}", pm.id));
        assert_eq!(info.agent_id, "team-automation");

        // Re-syncing does not double-mint a different token
        state.team.sync_all_workspaces(&state);
        let env_after = std::fs::read_to_string(pm_ws.join(".clankers/env")).unwrap();
        assert_eq!(env_before, env_after);

        handle.abort();
        let _ = std::fs::remove_dir_all(&tmp_data);
    }

    #[tokio::test]
    async fn test_trigger_queue_cap_coalescing_dedupe_and_stop() {
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 47821);
        let pm = create_test_persona(&state.db, "Planner", "PM", 30);

        // Hold persona's running slot to deterministically test queueing, dedupe, and max-10 cap
        let mut stop_rx = state
            .team
            .test_hold_running_slot(&pm.id)
            .expect("should acquire slot");

        let r1 = state
            .team
            .enqueue_trigger(
                state.clone(),
                pm.clone(),
                "Alert 1".into(),
                "webhook".into(),
                None,
                Some("dk-1".into()),
            )
            .unwrap();
        assert_eq!(r1.status, "queued");

        // Same dedupe_key while queued returns deduped with same trigger_id
        let r1_dup = state
            .team
            .enqueue_trigger(
                state.clone(),
                pm.clone(),
                "Alert 1 again".into(),
                "webhook".into(),
                None,
                Some("dk-1".into()),
            )
            .unwrap();
        assert_eq!(r1_dup.status, "deduped");
        assert_eq!(r1_dup.trigger_id, r1.trigger_id);

        // Enqueue 11 more distinct triggers -> total 12 enqueued while running -> queue stays capped at 10
        for i in 2..=12 {
            let r = state
                .team
                .enqueue_trigger(
                    state.clone(),
                    pm.clone(),
                    format!("Alert {i}"),
                    "webhook".into(),
                    None,
                    None,
                )
                .unwrap();
            assert_eq!(r.status, "queued");
        }

        // Stop fires the cancel handle
        assert!(state.team.stop_persona(&pm.id));
        assert!(stop_rx.try_recv().is_ok());

        // Release slot and verify queued triggers were capped at 10 (Alerts 3..=12)
        let drained = state.team.test_release_running_slot(&pm.id);
        assert_eq!(drained.len(), 10);
        assert_eq!(drained[0].event, "Alert 3");
        assert_eq!(drained[9].event, "Alert 12");
    }

    #[tokio::test]
    async fn test_turn_posted_suppresses_final_reply() {
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let state = AppState::new(db, agents, 47821);
        let pm = create_test_persona(&state.db, "Planner", "PM", 30);

        let count_before = team_db::list_messages(&state.db).unwrap().len();
        // Simulate persona posting via /post during a turn
        state.team.clear_turn_posted(&pm.id);
        let manual_msg =
            team_db::create_message(&state.db, "persona", Some(&pm.id), "Posted via API", None)
                .unwrap();
        state.team.mark_turn_posted(&pm.id, &manual_msg.id);

        let posted = state.team.take_turn_posted(&pm.id);
        assert_eq!(posted, Some(Some(manual_msg.id.clone())));
        assert!(runtime::should_suppress_final_reply(
            "Final assistant text",
            posted.is_some()
        ));
        // Only the manual message was created
        assert_eq!(team_db::list_messages(&state.db).unwrap().len(), count_before + 1);
    }

    #[tokio::test]
    async fn test_boot_reconciliation_unblocks_dedupe_keys_and_resets_running_personas() {
        let tmp_data = env::temp_dir().join(format!("clankers-boot-rec-{}", Uuid::new_v4()));
        let db = Database::open_in_memory().unwrap();
        let agents = AgentRegistry::open_in_temp().unwrap();
        let mut state = AppState::new(db, agents, 47821);
        state.team = TeamRunner::with_data_dir(&tmp_data);
        let created = create_test_persona(&state.db, "Planner", "PM", 30);

        // Simulate a previous backend crash: persona left "running" and two triggers left queued/running with dedupe keys
        team_db::update_persona_run_state(&state.db, &created.id, "running", None).unwrap();
        let stale_q = TeamTriggerRecord {
            id: "trg_stale_q".into(),
            persona_id: created.id.clone(),
            source: "poller".into(),
            event: "Old queued event".into(),
            payload: None,
            dedupe_key: Some("poller-item-99".into()),
            status: "queued".into(),
            error: None,
            message_id: None,
            created_at: Utc::now().to_rfc3339(),
            started_at: None,
            finished_at: None,
        };
        let stale_r = TeamTriggerRecord {
            id: "trg_stale_r".into(),
            persona_id: created.id.clone(),
            source: "poller".into(),
            event: "Old running event".into(),
            payload: None,
            dedupe_key: Some("poller-item-100".into()),
            status: "running".into(),
            error: None,
            message_id: None,
            created_at: Utc::now().to_rfc3339(),
            started_at: Some(Utc::now().to_rfc3339()),
            finished_at: None,
        };
        assert!(team_db::insert_trigger_if_not_deduped(&state.db, &stale_q)
            .unwrap()
            .is_none());
        assert!(team_db::insert_trigger_if_not_deduped(&state.db, &stale_r)
            .unwrap()
            .is_none());

        // Boot reconciliation via spawn_scheduler
        let handle = spawn_scheduler(state.clone());

        let pm = team_db::get_persona(&state.db, &created.id).unwrap().unwrap();
        assert_eq!(pm.status, "online");

        let triggers = team_db::list_triggers(&state.db, &created.id, 10).unwrap();
        assert_eq!(triggers.len(), 2);
        for t in &triggers {
            assert_eq!(t.status, "failed");
            assert_eq!(t.error.as_deref(), Some("Interrupted by backend restart"));
            assert!(t.finished_at.is_some());
        }

        // Same dedupe_key now succeeds and starts instead of returning "deduped"
        let fresh = state
            .team
            .enqueue_trigger(
                state.clone(),
                pm,
                "Retried after restart".into(),
                "poller".into(),
                None,
                Some("poller-item-99".into()),
            )
            .unwrap();
        assert_eq!(fresh.status, "started");
        assert_ne!(fresh.trigger_id, "trg_stale_q");

        handle.abort();
        let _ = std::fs::remove_dir_all(&tmp_data);
    }

    #[test]
    fn test_personal_bot_prompt_guidance_includes_grok_bot_inbox_and_ui_commands() {
        let persona = sample_persona_record("pm", "Maya", "PM");
        let ctx = RunnerContext {
            recent_outcomes: vec![],
            recent_chats: vec![],
            recent_messages: vec![],
            existing_ref_codes: HashSet::new(),
            open_linear_issues: vec![],
            active_work_items: vec![],
        };
        // JSON-only LLM prompt should NOT include shell CLI commands
        let llm_prompt = build_llm_prompt(&persona, &ctx, None);
        assert!(
            !llm_prompt.contains("clankers grok-bot"),
            "LLM-only JSON prompt should not embed shell CLI commands"
        );

        // Synced workspace INSTRUCTIONS.md (for ACP/Cursor personal bots) includes full Bot Inbox & Grok Bot guidance
        let tmp_root = env::temp_dir().join(format!("clankers-guidance-ws-{}", Uuid::new_v4()));
        let ws = workspace::sync_persona_workspace(
            &tmp_root,
            &persona,
            "http://127.0.0.1:47821",
            "tok_test",
        )
        .unwrap();
        let instructions = std::fs::read_to_string(ws.join("INSTRUCTIONS.md")).unwrap();
        for expected in [
            "clankers grok-bot list",
            "clankers grok-bot ask <bot>",
            "clankers chats create --inbox --inbox-badge \"Prepping\"",
            "clankers chats update <chat-id> --inbox-badge \"Spec ready\"",
            "clankers ui open chat --id <chat-id>",
            "clankers ui toast",
        ] {
            assert!(
                PERSONAL_BOT_CLI_GUIDANCE.contains(expected),
                "expected PERSONAL_BOT_CLI_GUIDANCE to contain `{expected}`"
            );
            assert!(
                instructions.contains(expected),
                "expected INSTRUCTIONS.md to contain `{expected}`"
            );
        }
        let _ = std::fs::remove_dir_all(&tmp_root);
    }

    #[tokio::test]
    async fn test_poll_linear_issue_changes_baselines_then_dispatches_updates_and_manual_scan() {
        let db = Database::open_in_memory().unwrap();
        let mut settings = db.get_settings().unwrap();
        settings.linear_api_key = "lin_test_key".into();
        db.save_settings(&settings).unwrap();

        let agents = AgentRegistry::open_in_temp().unwrap();
        let (ext, stub_handle) =
            crate::external_integrations::test_stub::spawn_external_api_stub().await;
        let mut state = AppState::new(db, agents, 0);
        state.external = ext;

        // Create a Scout persona subscribed to `linear.issue`
        let scout = team_db::create_persona(
            &state.db,
            crate::team::models::CreatePersonaReq {
                name: "Scout".into(),
                role: "Work Scout".into(),
                initials: Some("SC".into()),
                accent: Some("#5e6ad2".into()),
                avatar: None,
                system_prompt: "Watch Linear and stage Inbox drafts.".into(),
                enabled: Some(true),
                schedule_minutes: Some(0),
                cron_expr: None,
                sources: Some(vec!["linear".into()]),
                event_subscriptions: Some(vec!["linear.issue".into()]),
                runtime: Some("llm".into()),
                agent_id: None,
                model: None,
                routing_mode: None,
            },
        )
        .unwrap();

        // Hold Scout's running slot so triggers stay queued and inspectable deterministically
        let _stop_rx = state
            .team
            .test_hold_running_slot(&scout.id)
            .expect("acquire slot");

        // 1. First background poll baselines issues without dispatching spam
        let first = state
            .team
            .poll_linear_issue_changes(&state, false)
            .await
            .unwrap();
        assert_eq!(first, 0, "first poll should baseline without spamming");
        let snaps = team_db::list_linear_issue_snapshots(&state.db).unwrap();
        assert!(!snaps.is_empty(), "snapshots should be persisted after first poll");

        // 2. Second background poll with unchanged issues dispatches 0
        let second = state
            .team
            .poll_linear_issue_changes(&state, false)
            .await
            .unwrap();
        assert_eq!(second, 0, "unchanged issues should not dispatch");

        // 3. Simulate an issue's updated_at advancing by rewinding one persisted snapshot
        let mut stale = snaps.values().next().unwrap().clone();
        stale.updated_at = "2020-01-01T00:00:00Z".into();
        team_db::upsert_linear_issue_snapshots(&state.db, &[stale]).unwrap();

        let third = state
            .team
            .poll_linear_issue_changes(&state, false)
            .await
            .unwrap();
        assert_eq!(third, 1, "changed open assigned issue should dispatch once");
        let triggers = team_db::list_triggers(&state.db, &scout.id, 20).unwrap();
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].source, "linear");
        assert!(triggers[0].event.contains("updated"));

        // 4. Manual scan (`force_surface_assigned = true`) surfaces assigned open issues even if seen
        let manual = state
            .team
            .poll_linear_issue_changes(&state, true)
            .await
            .unwrap();
        assert!(manual >= 1, "manual scan should surface open assigned issues");

        stub_handle.abort();
    }
}
