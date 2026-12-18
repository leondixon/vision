pub mod backends;
pub mod engine;
pub mod mentions;
pub mod routes;
pub mod store;
pub mod types;
pub mod workspace;

use crate::acp_manager::SessionTokenStore;
use crate::agent_registry::AgentRegistry;
use crate::db::Database;
use crate::mcp_registry::McpRegistry;
use crate::swarm::engine::SwarmInstance;
use crate::swarm::types::{CreateSwarmRequest, SwarmEvent, SwarmMeta};
use crate::swarm::workspace::detect_repo_root;
use crate::ws::{EventHub, ServerEvent};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct SwarmManager {
    swarms_dir: PathBuf,
    clankers_api_url: String,
    hub: EventHub,
    session_tokens: SessionTokenStore,
    db: Option<Database>,
    agents: Option<AgentRegistry>,
    mcp: Option<McpRegistry>,
    instances: Arc<RwLock<HashMap<String, Arc<SwarmInstance>>>>,
}

impl SwarmManager {
    pub fn new(
        data_dir: PathBuf,
        port: u16,
        hub: EventHub,
        session_tokens: SessionTokenStore,
        db: Database,
        agents: AgentRegistry,
        mcp: McpRegistry,
    ) -> Self {
        let swarms_dir = data_dir.join("swarms");
        let clankers_api_url = format!("http://127.0.0.1:{}", port);
        let mgr = Self {
            swarms_dir,
            clankers_api_url,
            hub,
            session_tokens,
            db: Some(db),
            agents: Some(agents),
            mcp: Some(mcp),
            instances: Arc::new(RwLock::new(HashMap::new())),
        };
        mgr.load_existing();
        mgr
    }

    #[cfg(test)]
    pub fn new_for_test(
        data_dir: PathBuf,
        port: u16,
        hub: EventHub,
        session_tokens: SessionTokenStore,
    ) -> Self {
        let swarms_dir = data_dir.join("swarms");
        let clankers_api_url = format!("http://127.0.0.1:{}", port);
        let mgr = Self {
            swarms_dir,
            clankers_api_url,
            hub,
            session_tokens,
            db: None,
            agents: None,
            mcp: None,
            instances: Arc::new(RwLock::new(HashMap::new())),
        };
        mgr.load_existing();
        mgr
    }

    /// Rehydrate persisted swarms from `<data_dir>/swarms/*/swarm.db` (marking previously-running workers `stopped`).
    fn load_existing(&self) {
        let Ok(entries) = std::fs::read_dir(&self.swarms_dir) else {
            return;
        };
        let mut map = self.instances.write().unwrap();
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() || !dir.join("swarm.db").exists() {
                continue;
            }
            let Some(id) = dir.file_name().and_then(|s| s.to_str()).map(str::to_string) else {
                continue;
            };
            if let Ok(inst) = SwarmInstance::open_or_create(
                id.clone(),
                "Swarm".to_string(),
                PathBuf::from("."),
                None,
                dir,
                self.clankers_api_url.clone(),
                self.hub.clone(),
                self.session_tokens.clone(),
                self.db.clone(),
                self.agents.clone(),
                self.mcp.clone(),
                0,
                true,
            ) {
                if let Ok(meta) = inst.store.get_meta() {
                    let repo = if meta.repo_root.is_empty() {
                        PathBuf::from(".")
                    } else {
                        PathBuf::from(&meta.repo_root)
                    };
                    if let Ok(reloaded) = SwarmInstance::open_or_create(
                        id.clone(),
                        meta.title,
                        repo,
                        meta.chat_id,
                        self.swarms_dir.join(&id),
                        self.clankers_api_url.clone(),
                        self.hub.clone(),
                        self.session_tokens.clone(),
                        self.db.clone(),
                        self.agents.clone(),
                        self.mcp.clone(),
                        0,
                        true,
                    ) {
                        map.insert(id, reloaded);
                    }
                }
            }
        }
    }

    pub fn create_swarm(&self, req: CreateSwarmRequest) -> Result<SwarmMeta, String> {
        let id = req
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()[..8].to_string());

        if self.instances.read().unwrap().contains_key(&id) {
            return Err(format!("swarm '{}' already exists", id));
        }

        let repo_root = match req.repo_root.filter(|s| !s.trim().is_empty()) {
            Some(p) => detect_repo_root(&PathBuf::from(p)),
            None => std::env::current_dir()
                .map(|cwd| detect_repo_root(&cwd))
                .unwrap_or_else(|_| PathBuf::from(".")),
        };

        let dir = self.swarms_dir.join(&id);
        let inst = SwarmInstance::open_or_create(
            id.clone(),
            req.title,
            repo_root,
            req.chat_id,
            dir,
            self.clankers_api_url.clone(),
            self.hub.clone(),
            self.session_tokens.clone(),
            self.db.clone(),
            self.agents.clone(),
            self.mcp.clone(),
            req.stall_secs,
            false,
        )?;
        let meta = inst.store.get_meta()?;
        self.instances.write().unwrap().insert(id, inst);
        self.hub.publish(ServerEvent::SwarmEvent {
            swarm_id: meta.id.clone(),
            event: SwarmEvent::SwarmStatus {
                status: meta.status.clone(),
            },
        });
        Ok(meta)
    }

    pub fn get(&self, id: &str) -> Option<Arc<SwarmInstance>> {
        self.instances.read().unwrap().get(id).cloned()
    }

    pub fn list(&self) -> Vec<SwarmMeta> {
        self.list_for_chat(None)
    }

    pub fn list_for_chat(&self, chat_id: Option<&str>) -> Vec<SwarmMeta> {
        let chat_filter = chat_id.map(str::trim).filter(|s| !s.is_empty());
        let insts: Vec<Arc<SwarmInstance>> =
            self.instances.read().unwrap().values().cloned().collect();
        let mut out: Vec<SwarmMeta> = insts
            .into_iter()
            .filter_map(|i| i.store.get_meta().ok())
            .filter(|m| match chat_filter {
                Some(cid) => m.chat_id.as_deref() == Some(cid),
                None => true,
            })
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
    }

    /// Return the newest `live` swarm linked to `chat_id`, if any.
    pub fn live_for_chat(&self, chat_id: &str) -> Option<Arc<SwarmInstance>> {
        let cid = chat_id.trim();
        if cid.is_empty() {
            return None;
        }
        let insts: Vec<Arc<SwarmInstance>> =
            self.instances.read().unwrap().values().cloned().collect();
        insts
            .into_iter()
            .filter_map(|inst| {
                let meta = inst.store.get_meta().ok()?;
                if meta.chat_id.as_deref() == Some(cid) && meta.status == "live" {
                    Some((meta.created_at, meta.updated_at, inst))
                } else {
                    None
                }
            })
            .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
            .map(|(_, _, inst)| inst)
    }

    pub fn stop_for_chat(&self, chat_id: &str) -> usize {
        let insts: Vec<Arc<SwarmInstance>> =
            self.instances.read().unwrap().values().cloned().collect();
        let mut stopped = 0;
        for inst in insts {
            if let Ok(meta) = inst.store.get_meta() {
                if meta.chat_id.as_deref() == Some(chat_id) && meta.status != "stopped" {
                    inst.stop();
                    stopped += 1;
                }
            }
        }
        stopped
    }

    pub fn stop_swarm(&self, id: &str) -> Result<SwarmMeta, String> {
        let inst = self
            .get(id)
            .ok_or_else(|| format!("swarm '{}' not found", id))?;
        inst.stop();
        inst.store.get_meta()
    }

    pub fn delete_swarm(&self, id: &str) -> Result<(), String> {
        let removed = self.instances.write().unwrap().remove(id);
        if let Some(inst) = removed {
            inst.stop();
            let _ = std::fs::remove_dir_all(&inst.state_dir);
            Ok(())
        } else {
            Err(format!("swarm '{}' not found", id))
        }
    }

    pub fn active_working_members(&self) -> Vec<(String, String)> {
        let insts: Vec<(String, Arc<SwarmInstance>)> = self
            .instances
            .read()
            .unwrap()
            .iter()
            .map(|(id, inst)| (id.clone(), inst.clone()))
            .collect();
        let mut out = Vec::new();
        for (swarm_id, inst) in insts {
            for member in inst.working_member_names() {
                out.push((swarm_id.clone(), member));
            }
        }
        out
    }

    pub fn resume_worker_after_reload(&self, swarm_id: &str, member_name: &str) -> bool {
        let Some(inst) = self.get(swarm_id) else {
            return false;
        };
        inst.resume_worker_after_reload(member_name).unwrap_or(false)
    }

    pub fn shutdown_all(&self) {
        let insts: Vec<Arc<SwarmInstance>> =
            self.instances.read().unwrap().values().cloned().collect();
        for inst in insts {
            inst.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp_manager::SessionTokenStore;
    use crate::ws::EventHub;

    #[test]
    fn lists_and_stops_swarms_scoped_by_chat_id() {
        let tmp = std::env::temp_dir().join(format!("clankers-swarm-scope-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mgr = SwarmManager::new_for_test(tmp.clone(), 47821, EventHub::new(), SessionTokenStore::new());

        let s1 = mgr
            .create_swarm(CreateSwarmRequest {
                title: "Chat A clank".into(),
                id: Some("clank-a".into()),
                repo_root: Some(tmp.to_string_lossy().to_string()),
                chat_id: Some("chat-a".into()),
                stall_secs: 0,
            })
            .unwrap();
        let s2 = mgr
            .create_swarm(CreateSwarmRequest {
                title: "Chat B clank".into(),
                id: Some("clank-b".into()),
                repo_root: Some(tmp.to_string_lossy().to_string()),
                chat_id: Some("chat-b".into()),
                stall_secs: 0,
            })
            .unwrap();
        assert_eq!(s1.chat_id.as_deref(), Some("chat-a"));
        assert_eq!(s2.chat_id.as_deref(), Some("chat-b"));

        assert_eq!(mgr.list().len(), 2);
        let a_list = mgr.list_for_chat(Some("chat-a"));
        assert_eq!(a_list.len(), 1);
        assert_eq!(a_list[0].id, "clank-a");

        let c_list = mgr.list_for_chat(Some("chat-c"));
        assert!(c_list.is_empty());

        let stopped = mgr.stop_for_chat("chat-a");
        assert_eq!(stopped, 1);
        assert_eq!(mgr.list_for_chat(Some("chat-a"))[0].status, "stopped");
        assert_eq!(mgr.list_for_chat(Some("chat-b"))[0].status, "live");

        mgr.shutdown_all();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn create_swarm_emits_live_status_event() {
        let tmp = std::env::temp_dir().join(format!("clankers-swarm-event-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let hub = EventHub::new();
        let mut rx = hub.subscribe();
        let mgr = SwarmManager::new_for_test(tmp.clone(), 47821, hub, SessionTokenStore::new());

        let meta = mgr
            .create_swarm(CreateSwarmRequest {
                title: "Event check".into(),
                id: Some("clank-ev".into()),
                repo_root: Some(tmp.to_string_lossy().to_string()),
                chat_id: Some("chat-ev".into()),
                stall_secs: 0,
            })
            .unwrap();

        let ev = rx.try_recv().expect("expected swarm creation event");
        match ev {
            ServerEvent::SwarmEvent { swarm_id, event } => {
                assert_eq!(swarm_id, meta.id);
                match event {
                    SwarmEvent::SwarmStatus { status } => assert_eq!(status, "live"),
                    other => panic!("unexpected swarm event: {:?}", other),
                }
            }
            other => panic!("unexpected server event: {:?}", other),
        }

        mgr.shutdown_all();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn updates_live_status_emits_event_and_resolves_live_for_chat() {
        let tmp = std::env::temp_dir().join(format!(
            "clankers-swarm-live-status-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let hub = EventHub::new();
        let mut rx = hub.subscribe();
        let mgr = SwarmManager::new_for_test(tmp.clone(), 47821, hub, SessionTokenStore::new());

        let meta = mgr
            .create_swarm(CreateSwarmRequest {
                title: "Review batch".into(),
                id: Some("clank-ls".into()),
                repo_root: Some(tmp.to_string_lossy().to_string()),
                chat_id: Some("chat-ls".into()),
                stall_secs: 0,
            })
            .unwrap();
        assert!(meta.live_status.is_none());
        let _ = rx.try_recv(); // initial SwarmStatus::live

        let inst = mgr.live_for_chat("chat-ls").expect("expected live swarm");
        assert_eq!(inst.swarm_id, "clank-ls");

        // Non-coordinator callers are rejected
        assert!(inst.set_live_status("Nope", "worker-1").is_err());

        // Setting live status persists to meta + overview and emits LiveStatusUpdated
        let updated = inst
            .set_live_status("  Running cross-family\n  reviews on NEX-153  ", "coordinator")
            .unwrap();
        assert_eq!(
            updated.live_status.as_ref().map(|s| s.text.as_str()),
            Some("Running cross-family reviews on NEX-153")
        );
        let ov = inst.overview().unwrap();
        assert_eq!(
            ov.live_status.as_ref().map(|s| s.text.as_str()),
            Some("Running cross-family reviews on NEX-153")
        );

        let ev = rx.try_recv().expect("expected LiveStatusUpdated event");
        match ev {
            ServerEvent::SwarmEvent { swarm_id, event } => {
                assert_eq!(swarm_id, "clank-ls");
                match event {
                    SwarmEvent::LiveStatusUpdated { live_status } => {
                        assert_eq!(
                            live_status.as_ref().map(|s| s.text.as_str()),
                            Some("Running cross-family reviews on NEX-153")
                        );
                    }
                    other => panic!("unexpected swarm event: {:?}", other),
                }
            }
            other => panic!("unexpected server event: {:?}", other),
        }

        // Clearing live status with blank string sets None
        let cleared = inst.set_live_status("   ", "coordinator").unwrap();
        assert!(cleared.live_status.is_none());

        // Stopping removes it from live_for_chat
        inst.stop();
        assert!(mgr.live_for_chat("chat-ls").is_none());

        mgr.shutdown_all();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
