pub mod backends;
pub mod engine;
pub mod mentions;
pub mod routes;
pub mod store;
pub mod types;
pub mod workspace;

use crate::acp_manager::SessionTokenStore;
use crate::swarm::engine::SwarmInstance;
use crate::swarm::types::{CreateSwarmRequest, SwarmMeta};
use crate::swarm::workspace::detect_repo_root;
use crate::ws::EventHub;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct SwarmManager {
    swarms_dir: PathBuf,
    clankers_api_url: String,
    hub: EventHub,
    session_tokens: SessionTokenStore,
    instances: Arc<RwLock<HashMap<String, Arc<SwarmInstance>>>>,
}

impl SwarmManager {
    pub fn new(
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
            req.stall_secs,
            false,
        )?;
        let meta = inst.store.get_meta()?;
        self.instances.write().unwrap().insert(id, inst);
        Ok(meta)
    }

    pub fn get(&self, id: &str) -> Option<Arc<SwarmInstance>> {
        self.instances.read().unwrap().get(id).cloned()
    }

    pub fn list(&self) -> Vec<SwarmMeta> {
        let insts: Vec<Arc<SwarmInstance>> =
            self.instances.read().unwrap().values().cloned().collect();
        let mut out: Vec<SwarmMeta> = insts
            .into_iter()
            .filter_map(|i| i.store.get_meta().ok())
            .collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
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

    pub fn shutdown_all(&self) {
        let insts: Vec<Arc<SwarmInstance>> =
            self.instances.read().unwrap().values().cloned().collect();
        for inst in insts {
            inst.stop();
        }
    }
}
