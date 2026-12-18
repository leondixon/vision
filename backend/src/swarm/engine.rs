use crate::acp_manager::SessionTokenStore;
use crate::agent_registry::AgentRegistry;
use crate::db::Database;
use crate::mcp_registry::McpRegistry;
use crate::swarm::backends::{self, RunningProcesses, TurnRequest};
use crate::swarm::mentions::{should_wake_member, validate_channel_name, validate_member_name};
use crate::swarm::store::SwarmStore;
use crate::swarm::types::{
    AddWorkerRequest, AddWorkerResponse, BackendKind, BoardMessage, Channel, Member,
    MemberActivity, MemberState, ModelFamily, SwarmEvent, SwarmGraph, SwarmMeta, SwarmOverview,
    SwarmPlan, SwarmSnapshot, WaitResponse,
};
use crate::swarm::workspace::{cleanup_workspace, prepare_workspace};
use crate::ws::{EventHub, ServerEvent};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, oneshot, Notify};
use tokio::time::{sleep, Duration};

pub struct SwarmInstance {
    pub swarm_id: String,
    pub repo_root: PathBuf,
    pub state_dir: PathBuf,
    pub store: Arc<SwarmStore>,
    pub local_events: broadcast::Sender<SwarmEvent>,
    pub hub: EventHub,
    pub session_tokens: SessionTokenStore,
    pub db: Option<Database>,
    pub agents: Option<AgentRegistry>,
    pub mcp: Option<McpRegistry>,
    pub clankers_api_url: String,
    pub board_notify: Arc<Notify>,
    pub procs: RunningProcesses,
    cancel_handles: Mutex<HashMap<String, oneshot::Sender<()>>>,
    pending_wakeups: Mutex<HashSet<String>>,
    pending_prompts: Mutex<HashMap<String, Vec<String>>>,
    pending_forks: Mutex<HashSet<String>>,
    monitor_handle: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl SwarmInstance {
    #[allow(clippy::too_many_arguments)]
    pub fn open_or_create(
        swarm_id: String,
        title: String,
        repo_root: PathBuf,
        chat_id: Option<String>,
        state_dir: PathBuf,
        clankers_api_url: String,
        hub: EventHub,
        session_tokens: SessionTokenStore,
        db: Option<Database>,
        agents: Option<AgentRegistry>,
        mcp: Option<McpRegistry>,
        stall_secs: u64,
        mark_stopped_on_open: bool,
    ) -> Result<Arc<Self>, String> {
        std::fs::create_dir_all(&state_dir).map_err(|e| format!("create swarm dir: {}", e))?;
        let db_path = state_dir.join("swarm.db");
        let store = Arc::new(SwarmStore::open(&db_path)?);
        if mark_stopped_on_open {
            store.mark_running_as_stopped()?;
        } else {
            store.init_meta(
                &swarm_id,
                &title,
                &repo_root.to_string_lossy(),
                chat_id.as_deref(),
            )?;
        }

        let (local_events, _) = broadcast::channel(512);

        let inst = Arc::new(Self {
            swarm_id,
            repo_root,
            state_dir,
            store,
            local_events,
            hub,
            session_tokens,
            db,
            agents,
            mcp,
            clankers_api_url,
            board_notify: Arc::new(Notify::new()),
            procs: RunningProcesses::default(),
            cancel_handles: Mutex::new(HashMap::new()),
            pending_wakeups: Mutex::new(HashSet::new()),
            pending_prompts: Mutex::new(HashMap::new()),
            pending_forks: Mutex::new(HashSet::new()),
            monitor_handle: Mutex::new(None),
        });

        if !mark_stopped_on_open && stall_secs > 0 {
            inst.spawn_stall_monitor(stall_secs);
        }

        Ok(inst)
    }

    fn emit(&self, event: SwarmEvent) {
        let _ = self.local_events.send(event.clone());
        self.hub.publish(ServerEvent::SwarmEvent {
            swarm_id: self.swarm_id.clone(),
            event,
        });
    }

    pub fn stop(&self) {
        if let Some(h) = self.monitor_handle.lock().unwrap().take() {
            h.abort();
        }
        for (_, tx) in self.cancel_handles.lock().unwrap().drain() {
            let _ = tx.send(());
        }
        self.procs.kill_all();
        let _ = self.store.mark_running_as_stopped();
        let _ = self.store.set_status("stopped");
        self.emit(SwarmEvent::SwarmStatus {
            status: "stopped".to_string(),
        });
    }

    pub fn snapshot(&self) -> Result<SwarmSnapshot, String> {
        let meta = self.store.get_meta()?;
        let overview = self.store.build_overview()?;
        let plan = self.store.get_plan();
        let members = self.store.list_members(true)?;
        let channels = self.store.list_channels()?;
        let board = self
            .store
            .read_board(None, None, Some("*"), None, None, None, None)?;
        let graph = self.store.build_graph()?;
        Ok(SwarmSnapshot {
            meta,
            overview,
            plan,
            members,
            channels,
            board,
            graph,
        })
    }

    pub fn overview(&self) -> Result<SwarmOverview, String> {
        self.store.build_overview()
    }

    pub fn graph(&self) -> Result<SwarmGraph, String> {
        self.store.build_graph()
    }

    pub fn set_title(&self, title: &str, caller: &str) -> Result<SwarmMeta, String> {
        if caller != "coordinator" {
            return Err("only the coordinator may set the swarm title".to_string());
        }
        self.store.set_title(title)?;
        let meta = self.store.get_meta()?;
        self.emit(SwarmEvent::TitleUpdated {
            title: meta.title.clone(),
        });
        Ok(meta)
    }

    pub fn set_live_status(&self, text: &str, caller: &str) -> Result<SwarmMeta, String> {
        if caller != "coordinator" {
            return Err("only the coordinator may set the swarm live status".to_string());
        }
        let live_status = self.store.set_live_status(text)?;
        let meta = self.store.get_meta()?;
        self.emit(SwarmEvent::LiveStatusUpdated { live_status });
        Ok(meta)
    }

    pub fn set_plan(&self, plan: SwarmPlan) -> Result<SwarmOverview, String> {
        self.store.set_plan(&plan)?;
        let overview = self.store.build_overview()?;
        self.emit(SwarmEvent::PlanUpdated {
            plan,
            overview: overview.clone(),
        });
        Ok(overview)
    }

    // --- Channels ---

    pub fn create_channel(
        &self,
        raw_name: &str,
        topic: &str,
        caller: &str,
    ) -> Result<Channel, String> {
        let name = raw_name.trim_start_matches('#');
        validate_channel_name(name)?;
        let ch = self.store.create_channel(name, topic, caller)?;
        self.emit(SwarmEvent::ChannelCreated {
            channel: ch.clone(),
        });
        Ok(ch)
    }

    pub fn subscribe_channel(
        &self,
        raw_channel: &str,
        member_name: &str,
        caller: &str,
    ) -> Result<Channel, String> {
        let channel = raw_channel.trim_start_matches('#');
        let Some(ch) = self.store.get_channel(channel)? else {
            return Err(format!("channel '{}' not found", channel));
        };
        if ch.archived {
            return Err(format!("channel '{}' is archived", channel));
        }
        let Some(mut member) = self.store.get_member(member_name)? else {
            return Err(format!("member '{}' not found", member_name));
        };
        if caller != "coordinator" && caller != member.name && caller != member.added_by {
            return Err(format!(
                "'{}' is not allowed to change channels for '{}'",
                caller, member_name
            ));
        }
        if !member.channels.iter().any(|c| c == channel) {
            member.channels.push(channel.to_string());
            self.store
                .update_member_channels(member_name, &member.channels)?;
        }
        let updated = self
            .store
            .get_channel(channel)?
            .ok_or_else(|| format!("channel '{}' disappeared", channel))?;
        self.emit(SwarmEvent::ChannelUpdated {
            channel: updated.clone(),
        });
        Ok(updated)
    }

    pub fn unsubscribe_channel(
        &self,
        raw_channel: &str,
        member_name: &str,
        caller: &str,
    ) -> Result<Channel, String> {
        let channel = raw_channel.trim_start_matches('#');
        if channel == "main" {
            return Err("cannot unsubscribe from 'main'".to_string());
        }
        let Some(mut member) = self.store.get_member(member_name)? else {
            return Err(format!("member '{}' not found", member_name));
        };
        if caller != "coordinator" && caller != member.name && caller != member.added_by {
            return Err(format!(
                "'{}' is not allowed to change channels for '{}'",
                caller, member_name
            ));
        }
        member.channels.retain(|c| c != channel);
        self.store
            .update_member_channels(member_name, &member.channels)?;
        let updated = self
            .store
            .get_channel(channel)?
            .ok_or_else(|| format!("channel '{}' not found", channel))?;
        self.emit(SwarmEvent::ChannelUpdated {
            channel: updated.clone(),
        });
        Ok(updated)
    }

    pub fn archive_channel(&self, raw_channel: &str) -> Result<Channel, String> {
        let channel = raw_channel.trim_start_matches('#');
        let updated = self.store.archive_channel(channel)?;
        self.emit(SwarmEvent::ChannelUpdated {
            channel: updated.clone(),
        });
        Ok(updated)
    }

    // --- Members ---

    pub fn add_workers(
        self: &Arc<Self>,
        req: AddWorkerRequest,
    ) -> Result<AddWorkerResponse, String> {
        let caller = req
            .added_by
            .clone()
            .unwrap_or_else(|| "coordinator".to_string());

        let mut channels: Vec<String> = if !req.channels.is_empty() {
            req.channels
                .iter()
                .map(|c| c.trim_start_matches('#').to_string())
                .collect()
        } else if caller != "coordinator" {
            self.store
                .get_member(&caller)?
                .map(|m| m.channels)
                .unwrap_or_else(|| vec!["main".to_string()])
        } else {
            vec!["main".to_string()]
        };

        for ch in &channels {
            if ch == "main" {
                continue;
            }
            let Some(c) = self.store.get_channel(ch)? else {
                return Err(format!("channel '{}' does not exist; create it first", ch));
            };
            if c.archived {
                return Err(format!("channel '{}' is archived", ch));
            }
        }
        let default_channel = channels
            .first()
            .cloned()
            .unwrap_or_else(|| "main".to_string());
        if !channels.iter().any(|c| c == "main") {
            channels.push("main".to_string());
        }

        let model = req
            .model
            .clone()
            .unwrap_or_else(|| "gemini-4-neon-high".to_string());
        let backend = req
            .backend
            .unwrap_or_else(|| BackendKind::infer_from_model(&model));

        let mut specs: Vec<(String, Option<String>, String)> = Vec::new();
        if let Some(ref tasks) = req.tasks {
            if tasks.is_empty() {
                return Err("tasks must not be empty".to_string());
            }
            for (idx, slice) in tasks.iter().enumerate() {
                let name = format!("{}-{}", req.name, idx + 1);
                validate_member_name(&name)?;
                let full_brief = format!("{}\n\nAssigned slice: {}", req.brief, slice);
                specs.push((name, Some(req.name.clone()), full_brief));
            }
        } else if let Some(n) = req.n {
            if n == 0 || n > 32 {
                return Err("n must be between 1 and 32".to_string());
            }
            if n == 1 {
                validate_member_name(&req.name)?;
                specs.push((req.name.clone(), None, req.brief.clone()));
            } else {
                for idx in 1..=n {
                    let name = format!("{}-{}", req.name, idx);
                    validate_member_name(&name)?;
                    specs.push((name, Some(req.name.clone()), req.brief.clone()));
                }
            }
        } else {
            validate_member_name(&req.name)?;
            specs.push((req.name.clone(), None, req.brief.clone()));
        }

        for (name, _, _) in &specs {
            if self.store.get_member(name)?.is_some() {
                return Err(format!(
                    "member '{}' already exists (killed names cannot be reused; pick a new name like '{}-2')",
                    name, name
                ));
            }
        }

        let mut fork_session_id: Option<String> = None;
        let mut fork_digest: Option<String> = None;
        if let Some(ref fork_from) = req.fork {
            if fork_from == "coordinator" {
                fork_digest = Some(self.build_fork_digest("coordinator")?);
            } else {
                let Some(src) = self.store.get_member(fork_from)? else {
                    return Err(format!("fork source member '{}' not found", fork_from));
                };
                if src.backend == BackendKind::Claude
                    && backend == BackendKind::Claude
                    && src.session_id.is_some()
                {
                    fork_session_id = src.session_id.clone();
                } else {
                    fork_digest = Some(self.build_fork_digest(fork_from)?);
                }
            }
        }

        let _ = self.store.set_status("live");

        let mut created_members = Vec::new();
        let mut created_posts = Vec::new();
        let now = Utc::now();

        for (name, group_name, brief) in specs {
            let ws = prepare_workspace(
                &self.repo_root,
                &self.state_dir,
                &self.swarm_id,
                &name,
                req.workspace,
            )?;

            let post_text = format!("@{} {}", name, brief);
            let post = self
                .store
                .post_message(&caller, &default_channel, &post_text)?;
            self.emit(SwarmEvent::BoardPost {
                message: post.clone(),
            });
            self.board_notify.notify_waiters();

            let member = Member {
                name: name.clone(),
                role: req.role.clone().unwrap_or_else(|| "clanker".to_string()),
                group_name,
                added_by: caller.clone(),
                backend,
                family: ModelFamily::from_model(&model, backend),
                model: model.clone(),
                effort: req.effort.clone(),
                workspace_mode: req.workspace,
                workspace_path: ws.path,
                git_branch: ws.git_branch,
                state: MemberState::Waiting,
                session_id: fork_session_id.clone(),
                channels: channels.clone(),
                default_channel: default_channel.clone(),
                mentions_only: true,
                last_read_seq: post.seq,
                last_post_seq: None,
                last_post_at: None,
                last_error: None,
                quota_exhausted: false,
                activity: None,
                usage: Default::default(),
                created_at: now,
                updated_at: now,
            };

            self.store.insert_member(&member)?;
            if fork_session_id.is_some() {
                self.pending_forks.lock().unwrap().insert(name.clone());
            }

            self.emit(SwarmEvent::MemberAdded {
                member: member.clone(),
            });

            let initial_prompt =
                self.build_initial_worker_prompt(&member, &post, fork_digest.as_deref());
            self.enqueue_or_run_worker(&name, initial_prompt);

            created_members.push(member);
            created_posts.push(post);
        }

        Ok(AddWorkerResponse {
            members: created_members,
            posts: created_posts,
        })
    }

    pub fn post_message(
        self: &Arc<Self>,
        author: &str,
        channel: Option<&str>,
        text: &str,
    ) -> Result<BoardMessage, String> {
        let resolved_channel = if let Some(ch) = channel {
            ch.trim_start_matches('#').to_string()
        } else if author != "coordinator" {
            self.store
                .get_member(author)?
                .map(|m| m.default_channel)
                .unwrap_or_else(|| "main".to_string())
        } else {
            "main".to_string()
        };

        let msg = self.store.post_message(author, &resolved_channel, text)?;
        self.emit(SwarmEvent::BoardPost {
            message: msg.clone(),
        });
        self.board_notify.notify_waiters();

        if author == "coordinator" && msg.is_done && msg.mentions.is_empty() {
            let _ = self.store.set_status("done");
            self.emit(SwarmEvent::SwarmStatus {
                status: "done".to_string(),
            });
        } else if self.store.get_meta()?.status == "done" {
            let _ = self.store.set_status("live");
            self.emit(SwarmEvent::SwarmStatus {
                status: "live".to_string(),
            });
        }

        let archived = self.store.archived_channel_names();
        let members = self.store.list_members(false)?;
        for m in members {
            if should_wake_member(
                &m.name,
                m.group_name.as_deref(),
                &m.channels,
                m.mentions_only,
                &msg.author,
                &msg.channel,
                &msg.mentions,
                &msg.channel_mentions,
                &archived,
            ) {
                let wakeup_prompt = format!(
                    "New clank board message addressed to you (#{seq} in #{ch} by @{author}):\n\n{text}\n\n\
                     Read any additional unread posts with `clankers clank read --since {last_read} --as {name}` if needed, \
                     carry out the requested action, and post your reply with `clankers clank post --as {name} ...`.",
                    seq = msg.seq,
                    ch = msg.channel,
                    author = msg.author,
                    text = msg.text,
                    last_read = m.last_read_seq,
                    name = m.name
                );
                let _ = self.store.update_member_read_seq(&m.name, msg.seq);
                self.enqueue_or_run_worker(&m.name, wakeup_prompt);
            }
        }

        Ok(msg)
    }

    pub fn switch_model(
        self: &Arc<Self>,
        member_name: &str,
        model: &str,
        backend_opt: Option<BackendKind>,
        effort: Option<&str>,
        reason: Option<&str>,
        caller: &str,
    ) -> Result<Member, String> {
        let Some(member) = self.store.get_member(member_name)? else {
            return Err(format!("member '{}' not found", member_name));
        };
        if member.state == MemberState::Killed {
            return Err(format!(
                "member '{}' is killed and cannot be switched",
                member_name
            ));
        }
        if member.state == MemberState::Working {
            return Err(format!(
                "member '{}' is currently working; wait for it to finish before switching its model",
                member_name
            ));
        }
        if caller != "coordinator" && caller != member.name && caller != member.added_by {
            return Err(format!(
                "'{}' is not allowed to switch model for '{}'",
                caller, member_name
            ));
        }

        let new_backend = backend_opt.unwrap_or_else(|| BackendKind::infer_from_model(model));
        let crossed_backend = new_backend != member.backend;
        self.store
            .update_member_model(member_name, new_backend, model, effort, crossed_backend)?;

        let updated = self
            .store
            .get_member(member_name)?
            .ok_or_else(|| "member disappeared".to_string())?;

        self.emit(SwarmEvent::MemberModelChanged {
            name: member_name.to_string(),
            backend: new_backend,
            model: model.to_string(),
            effort: effort.map(|s| s.to_string()),
            reason: reason.map(|s| s.to_string()),
        });

        let reason_line = reason
            .map(|r| format!(" Reason: {}", r))
            .unwrap_or_default();
        let resume_prompt = if crossed_backend {
            let digest = self.build_fork_digest(member_name)?;
            format!(
                "Your backend/model was switched to {} ({}).{}\n\n\
                 Here is your prior board context:\n{}\n\n\
                 Resume any unfinished work in {} and post your update with `clankers clank post --as {} ...`.",
                model,
                new_backend.as_str(),
                reason_line,
                digest,
                updated.workspace_path,
                member_name
            )
        } else {
            format!(
                "Your model was switched to {} ({}).{} Resume any unfinished work and post your update to the board.",
                model,
                new_backend.as_str(),
                reason_line
            )
        };
        self.enqueue_or_run_worker(member_name, resume_prompt);

        Ok(updated)
    }

    pub fn working_member_names(&self) -> Vec<String> {
        self.store
            .list_members(false)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m.state == MemberState::Working)
            .map(|m| m.name)
            .collect()
    }

    pub fn resume_worker_after_reload(
        self: &Arc<Self>,
        member_name: &str,
    ) -> Result<bool, String> {
        let Some(member) = self.store.get_member(member_name)? else {
            return Ok(false);
        };
        if member.state == MemberState::Killed {
            return Ok(false);
        }
        self.enqueue_or_run_worker(
            member_name,
            "The local backend just reloaded to apply a dev update while your previous turn was running. Please continue your work from where you left off."
                .to_string(),
        );
        Ok(true)
    }

    pub fn kill_member(&self, target: &str, caller: &str) -> Result<Vec<String>, String> {
        let all = self.store.list_members(false)?;
        let targets: Vec<Member> = all
            .into_iter()
            .filter(|m| m.name == target || m.group_name.as_deref() == Some(target))
            .collect();

        if targets.is_empty() {
            return Err(format!("no active member or group named '{}'", target));
        }

        for m in &targets {
            if caller != "coordinator" && caller != m.added_by {
                return Err(format!(
                    "'{}' may only kill clankers it added ('{}' was added by '{}')",
                    caller, m.name, m.added_by
                ));
            }
        }

        let mut killed = Vec::new();
        for m in targets {
            if let Some(tx) = self.cancel_handles.lock().unwrap().remove(&m.name) {
                let _ = tx.send(());
            }
            self.procs.kill_member(&m.name);
            self.pending_wakeups.lock().unwrap().remove(&m.name);
            self.pending_prompts.lock().unwrap().remove(&m.name);

            self.store
                .update_member_state(&m.name, MemberState::Killed, None, false)?;
            self.store.update_member_activity(&m.name, None)?;
            cleanup_workspace(&self.repo_root, &m.workspace_path, m.workspace_mode);

            self.emit(SwarmEvent::MemberState {
                name: m.name.clone(),
                state: MemberState::Killed,
                last_error: None,
                quota_exhausted: false,
            });
            killed.push(m.name);
        }

        Ok(killed)
    }

    pub async fn wait_for_board(
        &self,
        since: i64,
        as_member: &str,
        mentions_only: bool,
        timeout_secs: u64,
    ) -> Result<WaitResponse, String> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(timeout_secs.max(1));

        loop {
            let matching = self.matching_messages_since(since, as_member, mentions_only)?;
            if !matching.is_empty() {
                let head = self.store.head_seq();
                if as_member != "coordinator" {
                    let _ = self.store.update_member_read_seq(as_member, head);
                }
                return Ok(WaitResponse {
                    woken: true,
                    head_seq: head,
                    messages: matching,
                });
            }

            let now = tokio::time::Instant::now();
            if now >= deadline {
                return Ok(WaitResponse {
                    woken: false,
                    head_seq: self.store.head_seq(),
                    messages: Vec::new(),
                });
            }

            let notified = self.board_notify.notified();
            let remaining = deadline - now;
            let _ = tokio::time::timeout(remaining, notified).await;
        }
    }

    fn matching_messages_since(
        &self,
        since: i64,
        as_member: &str,
        mentions_only: bool,
    ) -> Result<Vec<BoardMessage>, String> {
        let msgs = self
            .store
            .read_board(Some(since), None, Some("*"), None, None, None, None)?;
        if msgs.is_empty() {
            return Ok(Vec::new());
        }
        let archived = self.store.archived_channel_names();
        let (group, channels) = if as_member == "coordinator" {
            let all_ch: Vec<String> = self
                .store
                .list_channels()?
                .into_iter()
                .map(|c| c.name)
                .collect();
            (None, all_ch)
        } else if let Some(m) = self.store.get_member(as_member)? {
            (m.group_name, m.channels)
        } else {
            (None, vec!["main".to_string()])
        };

        let matched: Vec<BoardMessage> = msgs
            .into_iter()
            .filter(|msg| {
                should_wake_member(
                    as_member,
                    group.as_deref(),
                    &channels,
                    mentions_only,
                    &msg.author,
                    &msg.channel,
                    &msg.mentions,
                    &msg.channel_mentions,
                    &archived,
                )
            })
            .collect();
        Ok(matched)
    }

    fn enqueue_or_run_worker(self: &Arc<Self>, member_name: &str, prompt: String) {
        {
            let mut prompts = self.pending_prompts.lock().unwrap();
            prompts
                .entry(member_name.to_string())
                .or_default()
                .push(prompt);
        }

        let is_already_working = self
            .store
            .get_member(member_name)
            .ok()
            .flatten()
            .map(|m| m.state == MemberState::Working)
            .unwrap_or(false);

        if is_already_working {
            self.pending_wakeups
                .lock()
                .unwrap()
                .insert(member_name.to_string());
            return;
        }

        let inst = Arc::clone(self);
        let name = member_name.to_string();
        tokio::spawn(async move {
            inst.run_worker_loop(&name).await;
        });
    }

    async fn run_worker_loop(self: &Arc<Self>, member_name: &str) {
        loop {
            let next_prompt = {
                let mut prompts = self.pending_prompts.lock().unwrap();
                match prompts.remove(member_name) {
                    Some(v) if !v.is_empty() => v.join("\n\n---\n\n"),
                    _ => {
                        self.pending_wakeups.lock().unwrap().remove(member_name);
                        return;
                    }
                }
            };

            let Ok(Some(member)) = self.store.get_member(member_name) else {
                return;
            };
            if member.state == MemberState::Killed {
                return;
            }

            let pre_turn_post_seq = member.last_post_seq;
            let _ = self
                .store
                .update_member_state(member_name, MemberState::Working, None, false);
            self.emit(SwarmEvent::MemberState {
                name: member_name.to_string(),
                state: MemberState::Working,
                last_error: None,
                quota_exhausted: false,
            });

            let (cancel_tx, cancel_rx) = oneshot::channel();
            self.cancel_handles
                .lock()
                .unwrap()
                .insert(member_name.to_string(), cancel_tx);

            let fork_session = self.pending_forks.lock().unwrap().remove(member_name);

            // Mint a scoped Clankers session token for this worker turn
            let tok = self.session_tokens.mint(
                &format!("swarm:{}", self.swarm_id),
                member_name,
                &member.workspace_path,
            );

            let req = TurnRequest {
                swarm_id: self.swarm_id.clone(),
                clankers_api_url: self.clankers_api_url.clone(),
                session_token: Some(tok.token.clone()),
                member_name: member.name.clone(),
                backend: member.backend,
                model: member.model.clone(),
                effort: member.effort.clone(),
                workspace_path: member.workspace_path.clone(),
                session_id: member.session_id.clone(),
                fork_session,
                prompt: next_prompt,
            };

            let store_act = Arc::clone(&self.store);
            let local_act = self.local_events.clone();
            let hub_act = self.hub.clone();
            let sid_act = self.swarm_id.clone();
            let name_act = member_name.to_string();
            let on_activity = Arc::new(move |act: MemberActivity| {
                let _ = store_act.update_member_activity(&name_act, Some(&act));
                let ev = SwarmEvent::MemberActivity {
                    name: name_act.clone(),
                    activity: act,
                };
                let _ = local_act.send(ev.clone());
                hub_act.publish(ServerEvent::SwarmEvent {
                    swarm_id: sid_act.clone(),
                    event: ev,
                });
            });

            let local_q = self.local_events.clone();
            let hub_q = self.hub.clone();
            let sid_q = self.swarm_id.clone();
            let name_q = member_name.to_string();
            let on_quota = Arc::new(move |pool: String, detail: String| {
                let ev = SwarmEvent::QuotaWarning {
                    member: name_q.clone(),
                    pool,
                    detail,
                };
                let _ = local_q.send(ev.clone());
                hub_q.publish(ServerEvent::SwarmEvent {
                    swarm_id: sid_q.clone(),
                    event: ev,
                });
            });

            let settings = self
                .db
                .as_ref()
                .and_then(|d| d.get_settings().ok())
                .unwrap_or_default();
            let res = backends::run_turn(
                req,
                self.procs.clone(),
                cancel_rx,
                on_activity,
                on_quota,
                self.agents.clone(),
                self.mcp.clone(),
                settings,
            )
            .await;

            self.cancel_handles.lock().unwrap().remove(member_name);

            let Ok(Some(after_member)) = self.store.get_member(member_name) else {
                return;
            };
            if after_member.state == MemberState::Killed {
                return;
            }

            if let Some(ref sid) = res.session_id {
                let _ = self.store.update_member_session(member_name, sid);
            }
            if res.usage.turns > 0 || res.usage.input_tokens > 0 || res.usage.output_tokens > 0 {
                if let Ok(total_usage) = self.store.add_member_usage(member_name, &res.usage) {
                    self.emit(SwarmEvent::MemberUsage {
                        name: member_name.to_string(),
                        usage: total_usage,
                    });
                }
            }

            let _ = self.store.update_member_activity(member_name, None);
            let _ = self.store.update_member_state(
                member_name,
                MemberState::Waiting,
                res.error.clone(),
                res.quota_exhausted,
            );
            self.emit(SwarmEvent::MemberState {
                name: member_name.to_string(),
                state: MemberState::Waiting,
                last_error: res.error.clone(),
                quota_exhausted: res.quota_exhausted,
            });

            if res.quota_exhausted {
                let detail = res
                    .error
                    .clone()
                    .unwrap_or_else(|| "quota exhausted".to_string());
                self.emit(SwarmEvent::QuotaWarning {
                    member: member_name.to_string(),
                    pool: after_member.backend.as_str().to_string(),
                    detail: detail.clone(),
                });
                let _ = self.post_message(
                    "monitor",
                    Some("main"),
                    &format!(
                        "@coordinator [quota] clanker '{}' hit quota/rate-limit on {} ({}): {}. Switch its model with `clankers clank model {} <new-model>`.",
                        member_name, after_member.model, after_member.backend.as_str(), detail, member_name
                    ),
                );
                return;
            }

            let posted_during_turn = after_member.last_post_seq != pre_turn_post_seq;
            if !posted_during_turn && res.error.is_none() && !res.response_text.trim().is_empty() {
                let _ = self.post_message(
                    member_name,
                    Some(&after_member.default_channel),
                    res.response_text.trim(),
                );
            } else if !posted_during_turn {
                if let Some(ref err) = res.error {
                    let _ = self.post_message(
                        member_name,
                        Some(&after_member.default_channel),
                        &format!("@coordinator [error] Turn failed: {}", err),
                    );
                }
            }

            let has_more = self
                .pending_prompts
                .lock()
                .unwrap()
                .get(member_name)
                .map(|v| !v.is_empty())
                .unwrap_or(false);
            if !has_more {
                self.pending_wakeups.lock().unwrap().remove(member_name);
                return;
            }
        }
    }

    fn build_initial_worker_prompt(
        &self,
        member: &Member,
        brief_post: &BoardMessage,
        fork_digest: Option<&str>,
    ) -> String {
        let mut s = format!(
            "You are clanker `@{name}` in multi-provider clank `{swarm_id}` hosted by Clankers.\n\
             Your backend/model: `{backend}` / `{model}`.\n\
             Your workspace ({ws_mode}): `{ws_path}`{branch_note}.\n\
             Your default board channel: `#{ch}`.\n\n\
             ## Clank Board CLI Rules\n\
             - The `clankers` CLI is on PATH. Env vars `CLANKERS_API_URL`, `CLANKERS_SESSION_TOKEN`, and `CLANKERS_CLANK_ID={swarm_id}` are already set.\n\
             - Post updates and final deliverables to the board via:\n\
               `clankers clank post --as {name} \"@<recipient> [done] <summary>\"`\n\
               (or pipe multi-line markdown with `--stdin`).\n\
             - Read earlier board posts by `#seq` with `clankers clank read --seqs 4,6 --as {name}` or `--since 0`.\n\
             - Check who is on the clank with `clankers clank status`.\n\
             - `@name` is a wakeup doorbell: tag ONLY the peer(s) who act next, or `@coordinator` when done or blocked.\n\
             - Start your completion post with `[done]` after the `@mention` (e.g. `@coordinator [done] ...`).\n\
             - If your brief asks for screenshots, put `Screenshot: <absolute path> | <short caption>` on its own line.\n\
             - Once you post your result and finish your turn, simply exit — you sleep at zero cost until someone `@mentions` you.\n\
             - {harness_note}\n\n",
            name = member.name,
            swarm_id = self.swarm_id,
            backend = member.backend.as_str(),
            model = member.model,
            ws_mode = member.workspace_mode.as_str(),
            ws_path = member.workspace_path,
            branch_note = member
                .git_branch
                .as_ref()
                .map(|b| format!(" (branch `{}`)", b))
                .unwrap_or_default(),
            ch = member.default_channel,
            harness_note = crate::llm::HARNESS_CAPABILITIES_NOTE,
        );

        if let Some(digest) = fork_digest {
            s.push_str("## Forked Context Digest\n");
            s.push_str(digest);
            s.push_str("\n\n");
        }

        s.push_str(&format!(
            "## Your Assignment (board #{seq} by @{author})\n{text}\n",
            seq = brief_post.seq,
            author = brief_post.author,
            text = brief_post.text
        ));
        s
    }

    fn build_fork_digest(&self, source_name: &str) -> Result<String, String> {
        let msgs = self
            .store
            .read_board(None, None, Some("*"), None, None, None, None)?;
        let mut lines = Vec::new();
        for m in msgs.iter().rev().take(20).rev() {
            if m.author == source_name
                || m.mentions.iter().any(|x| x == source_name || x == "all")
                || source_name == "coordinator"
            {
                let snippet: String = m.text.chars().take(400).collect();
                lines.push(format!(
                    "#{} [{}] @{}: {}",
                    m.seq, m.channel, m.author, snippet
                ));
            }
        }
        if lines.is_empty() {
            Ok(format!("(No prior board posts involving @{})", source_name))
        } else {
            Ok(lines.join("\n"))
        }
    }

    fn spawn_stall_monitor(self: &Arc<Self>, interval_secs: u64) {
        let inst = Arc::clone(self);
        let handle = tokio::spawn(async move {
            let mut last_checked_head: i64 = 0;
            let mut quiet_ticks: u32 = 0;
            let mut alerts_for_head: u32 = 0;
            let mut last_alert_tick: u32 = 0;

            loop {
                sleep(Duration::from_secs(interval_secs)).await;

                let Ok(meta) = inst.store.get_meta() else {
                    continue;
                };
                if meta.status != "live" {
                    quiet_ticks = 0;
                    continue;
                }

                let Ok(members) = inst.store.list_members(false) else {
                    continue;
                };
                if members.is_empty() {
                    continue;
                }

                if members.iter().any(|m| m.state == MemberState::Working) {
                    quiet_ticks = 0;
                    continue;
                }

                let head = inst.store.head_seq();
                if head != last_checked_head {
                    last_checked_head = head;
                    quiet_ticks = 1;
                    alerts_for_head = 0;
                    last_alert_tick = 0;
                    continue;
                }

                quiet_ticks += 1;

                if alerts_for_head >= 3 {
                    continue;
                }
                if alerts_for_head == 0 && quiet_ticks < 2 {
                    continue;
                }
                if alerts_for_head > 0 && quiet_ticks.saturating_sub(last_alert_tick) < 3 {
                    continue;
                }

                let last_msg = inst.store.get_message(head).ok().flatten();
                let (target, reason) = if let Some(msg) = last_msg {
                    if msg.is_stall {
                        continue;
                    }
                    if let Some(unanswered) = msg.mentions.iter().find(|m| {
                        members.iter().any(|mem| {
                            &mem.name == *m
                                && mem.last_post_seq.unwrap_or(0) < msg.seq
                                && !mem.quota_exhausted
                        })
                    }) {
                        (
                            if alerts_for_head == 0 {
                                unanswered.clone()
                            } else {
                                "coordinator".to_string()
                            },
                            format!(
                                "#{} named @{} who is still waiting with no reply since {}",
                                msg.seq,
                                unanswered,
                                msg.created_at.format("%H:%M")
                            ),
                        )
                    } else {
                        (
                            "coordinator".to_string(),
                            format!(
                                "All {} live clanker(s) are waiting and board head #{} has not moved since {}",
                                members.len(),
                                msg.seq,
                                msg.created_at.format("%H:%M")
                            ),
                        )
                    }
                } else {
                    continue;
                };

                let text = format!("@{} [stall] {}", target, reason);
                if let Ok(posted) = inst.post_message("monitor", Some("main"), &text) {
                    last_checked_head = posted.seq;
                    alerts_for_head += 1;
                    last_alert_tick = quiet_ticks;
                    inst.emit(SwarmEvent::StallAlert {
                        seq: posted.seq,
                        target,
                        reason,
                    });
                }
            }
        });
        *self.monitor_handle.lock().unwrap() = Some(handle);
    }
}
