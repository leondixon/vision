use crate::integrations;
use crate::models::{AgentConfig, AgentStatusView, AppSettings, UpsertAgentReq};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct AgentRegistry {
    path: PathBuf,
    agents: Arc<RwLock<Vec<AgentConfig>>>,
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let as_path = Path::new(trimmed);
    if as_path.components().count() > 1 {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    if let Ok(path_var) = env::var("PATH") {
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(trimmed);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn current_exe_dir() -> Option<PathBuf> {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

pub fn resolve_mock_acp_binary() -> Option<PathBuf> {
    if let Some(dir) = current_exe_dir() {
        for ancestor in dir.ancestors().take(6) {
            let candidate = ancestor.join("clankers-mock-acp");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    find_in_path("clankers-mock-acp")
}

pub fn resolve_clankers_cli_dir() -> Option<PathBuf> {
    if let Some(dir) = current_exe_dir() {
        for ancestor in dir.ancestors().take(6) {
            if ancestor.join("clankers").is_file() {
                return Some(ancestor.to_path_buf());
            }
        }
        return Some(dir);
    }
    None
}

fn default_claude_acp_command() -> (String, Vec<String>) {
    if find_in_path("npx").is_some() {
        (
            "npx".to_string(),
            vec![
                "-y".to_string(),
                "@agentclientprotocol/claude-agent-acp".to_string(),
            ],
        )
    } else if find_in_path("bunx").is_some() {
        (
            "bunx".to_string(),
            vec!["@agentclientprotocol/claude-agent-acp".to_string()],
        )
    } else {
        (
            "npx".to_string(),
            vec![
                "-y".to_string(),
                "@agentclientprotocol/claude-agent-acp".to_string(),
            ],
        )
    }
}

pub fn default_agents() -> Vec<AgentConfig> {
    let (claude_cmd, claude_args) = default_claude_acp_command();
    vec![
        AgentConfig {
            id: "agy".to_string(),
            name: "Antigravity ACP".to_string(),
            description: "Local Antigravity coding agent over ACP (`agy acp`).".to_string(),
            transport: "acp".to_string(),
            command: "agy".to_string(),
            args: vec!["acp".to_string()],
            env: HashMap::new(),
            default_model: "neon".to_string(),
            enabled: true,
            builtin: true,
        },
        AgentConfig {
            id: "claude".to_string(),
            name: "Claude Code (ACP)".to_string(),
            description: "Claude Code via @agentclientprotocol/claude-agent-acp.".to_string(),
            transport: "acp".to_string(),
            command: claude_cmd,
            args: claude_args,
            env: HashMap::new(),
            default_model: "sonnet".to_string(),
            enabled: true,
            builtin: true,
        },
    ]
}

#[cfg(test)]
fn test_mock_agent() -> AgentConfig {
    AgentConfig {
        id: "mock".to_string(),
        name: "Mock ACP Agent".to_string(),
        description:
            "Lightweight built-in ACP agent for automated tests and offline UI development."
                .to_string(),
        transport: "acp".to_string(),
        command: "clankers-mock-acp".to_string(),
        args: vec![],
        env: HashMap::new(),
        default_model: "mock-default".to_string(),
        enabled: true,
        builtin: true,
    }
}

impl AgentRegistry {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("create data dir: {e}"))?;
        let path = data_dir.join("agents.json");
        let mut agents: Vec<AgentConfig> = if path.is_file() {
            match fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str::<Vec<AgentConfig>>(&s).ok())
            {
                Some(loaded) => loaded,
                None => default_agents(),
            }
        } else {
            default_agents()
        };

        // Sync built-in agents with defaults: prune retired built-ins (e.g. claude-cli, mock)
        // and ensure current built-ins are present without clobbering user customizations.
        let defaults = default_agents();
        let mut changed = !path.is_file();
        let before_len = agents.len();
        agents.retain(|a| !a.builtin || defaults.iter().any(|d| d.id == a.id));
        if agents.len() != before_len {
            changed = true;
        }
        for existing in &mut agents {
            if existing.builtin && existing.id == "agy" && existing.name == "Antigravity CLI" {
                existing.name = "Antigravity ACP".to_string();
                changed = true;
            }
        }
        for def in defaults {
            if !agents.iter().any(|a| a.id == def.id) {
                agents.push(def);
                changed = true;
            }
        }

        let reg = Self {
            path,
            agents: Arc::new(RwLock::new(agents)),
        };
        if changed {
            let _ = reg.persist();
        }
        Ok(reg)
    }

    #[cfg(test)]
    pub fn open_in_temp() -> Result<Self, String> {
        let dir = env::temp_dir().join(format!("clankers-agents-test-{}", uuid::Uuid::new_v4()));
        let reg = Self::open(&dir)?;
        {
            let mut guard = reg.agents.write().map_err(|e| e.to_string())?;
            if !guard.iter().any(|a| a.id == "mock") {
                guard.push(test_mock_agent());
            }
        }
        Ok(reg)
    }

    fn persist(&self) -> Result<(), String> {
        let list = self.agents.read().map_err(|e| e.to_string())?.clone();
        let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&self.path, json).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list(&self) -> Vec<AgentConfig> {
        self.agents
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| default_agents())
    }

    pub fn list_with_status(&self, settings: &AppSettings) -> Vec<AgentStatusView> {
        self.list()
            .into_iter()
            .map(|cfg| {
                let resolved = Self::resolve_command(&cfg, settings);
                let available = cfg.enabled && resolved.is_some();
                AgentStatusView {
                    config: cfg,
                    available,
                    resolved_command: resolved.map(|p| p.to_string_lossy().to_string()),
                }
            })
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<AgentConfig> {
        let trimmed = id.trim();
        self.agents
            .read()
            .ok()?
            .iter()
            .find(|a| a.id == trimmed)
            .cloned()
    }

    pub fn upsert(&self, req: UpsertAgentReq) -> Result<AgentConfig, String> {
        let id = req.id.trim().to_string();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return Err("Agent id must be non-empty alphanumeric, '-', or '_'".to_string());
        }
        let name = req.name.trim().to_string();
        if name.is_empty() {
            return Err("Agent name is required".to_string());
        }
        let command = req.command.trim().to_string();
        if command.is_empty() {
            return Err("Agent command is required".to_string());
        }

        let updated = {
            let mut guard = self.agents.write().map_err(|e| e.to_string())?;
            let existing_builtin = guard
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.builtin)
                .unwrap_or(false);
            let cfg = AgentConfig {
                id: id.clone(),
                name,
                description: req.description.trim().to_string(),
                transport: if req.transport.trim().is_empty() {
                    "acp".to_string()
                } else {
                    req.transport.trim().to_string()
                },
                command,
                args: req.args,
                env: req.env,
                default_model: req.default_model.trim().to_string(),
                enabled: req.enabled,
                builtin: existing_builtin,
            };
            if let Some(slot) = guard.iter_mut().find(|a| a.id == id) {
                *slot = cfg.clone();
            } else {
                guard.push(cfg.clone());
            }
            cfg
        };
        self.persist()?;
        Ok(updated)
    }

    pub fn delete(&self, id: &str) -> Result<bool, String> {
        let removed = {
            let mut guard = self.agents.write().map_err(|e| e.to_string())?;
            if let Some(agent) = guard.iter().find(|a| a.id == id) {
                if agent.builtin {
                    return Err("Built-in agents cannot be deleted; disable them instead".to_string());
                }
            } else {
                return Ok(false);
            }
            let before = guard.len();
            guard.retain(|a| a.id != id);
            guard.len() < before
        };
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    pub fn resolve_command(cfg: &AgentConfig, settings: &AppSettings) -> Option<PathBuf> {
        if cfg.id == "agy" && cfg.command == "agy" {
            return integrations::resolve_antigravity_cli(settings);
        }
        if cfg.id == "claude-cli" && cfg.command == "claude" {
            return integrations::resolve_claude_cli(settings);
        }
        if cfg.id == "mock" && cfg.command == "clankers-mock-acp" {
            return resolve_mock_acp_binary();
        }
        if let Some(p) = find_in_path(&cfg.command) {
            return Some(p);
        }
        // Fallback common macOS paths
        let mut fallbacks = vec![
            PathBuf::from("/opt/homebrew/bin").join(&cfg.command),
            PathBuf::from("/usr/local/bin").join(&cfg.command),
        ];
        if let Some(home) = dirs::home_dir() {
            fallbacks.push(home.join(".local/bin").join(&cfg.command));
            fallbacks.push(home.join(".bun/bin").join(&cfg.command));
            fallbacks.push(home.join(".cargo/bin").join(&cfg.command));
        }
        fallbacks.into_iter().find(|p| p.is_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_registry_defaults_and_crud() {
        let dir = env::temp_dir().join(format!("clankers-reg-{}", uuid::Uuid::new_v4()));
        let reg = AgentRegistry::open(&dir).unwrap();
        let list = reg.list();
        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|a| a.id == "agy"));
        assert!(list.iter().any(|a| a.id == "claude"));
        assert!(!list.iter().any(|a| a.id == "claude-cli"));
        assert!(!list.iter().any(|a| a.id == "mock"));

        let custom = reg
            .upsert(UpsertAgentReq {
                id: "my-acp".into(),
                name: "My Custom ACP".into(),
                description: "Custom agent".into(),
                transport: "acp".into(),
                command: "echo".into(),
                args: vec!["hello".into()],
                env: HashMap::new(),
                default_model: "default".into(),
                enabled: true,
            })
            .unwrap();
        assert_eq!(custom.id, "my-acp");
        assert!(!custom.builtin);

        // Re-open from disk and verify persistence
        let reg2 = AgentRegistry::open(&dir).unwrap();
        assert!(reg2.get("my-acp").is_some());

        // Cannot delete builtin
        assert!(reg2.delete("agy").is_err());
        assert!(reg2.delete("claude").is_err());
        // Can delete custom
        assert!(reg2.delete("my-acp").unwrap());
        assert!(reg2.get("my-acp").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_agent_registry_prunes_retired_builtins_on_open() {
        let dir = env::temp_dir().join(format!("clankers-reg-prune-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let legacy = serde_json::json!([
            {
                "id": "agy",
                "name": "Antigravity CLI",
                "description": "Local Antigravity",
                "transport": "acp",
                "command": "agy",
                "args": ["acp"],
                "env": {},
                "default_model": "neon",
                "enabled": true,
                "builtin": true
            },
            {
                "id": "claude-cli",
                "name": "Claude Code (CLI)",
                "description": "Legacy CLI",
                "transport": "claude_cli",
                "command": "claude",
                "args": [],
                "env": {},
                "default_model": "sonnet",
                "enabled": true,
                "builtin": true
            },
            {
                "id": "mock",
                "name": "Mock ACP Agent",
                "description": "Mock",
                "transport": "acp",
                "command": "clankers-mock-acp",
                "args": [],
                "env": {},
                "default_model": "mock-default",
                "enabled": true,
                "builtin": true
            }
        ]);
        fs::write(
            dir.join("agents.json"),
            serde_json::to_string_pretty(&legacy).unwrap(),
        )
        .unwrap();

        let reg = AgentRegistry::open(&dir).unwrap();
        let list = reg.list();
        assert_eq!(list.len(), 2);
        assert_eq!(reg.get("agy").unwrap().name, "Antigravity ACP");
        assert!(reg.get("claude").is_some());
        assert!(reg.get("claude-cli").is_none());
        assert!(reg.get("mock").is_none());

        let _ = fs::remove_dir_all(&dir);
    }
}
