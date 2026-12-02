use crate::db::Database;
use crate::models::{
    AcpPermissionOption, AppSettings, Bot, Project, Thread, ThreadStreamEvent, WorkingBot,
};
use axum::response::sse::Event;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

const COORDINATOR_BOT_ID: &str = "antigravity-coordinator";
const COORDINATOR_BOT_NAME: &str = "Antigravity Coordinator";
const COORDINATOR_BOT_SHAPE: &str = "star";
const COORDINATOR_BOT_COLOR: &str = "#6366f1";
const ACP_TURN_TIMEOUT_SECS: u64 = 600;
const BOARD_POLL_INTERVAL_MS: u64 = 400;

#[derive(Debug, Clone)]
pub struct AcpPermissionDecision {
    pub outcome: String,
    pub option_id: Option<String>,
}

struct PendingPermission {
    thread_id: String,
    tx: oneshot::Sender<AcpPermissionDecision>,
}

#[derive(Clone, Default)]
pub struct AcpSwarmManager {
    pending_permissions: Arc<Mutex<HashMap<String, PendingPermission>>>,
    cancel_senders: Arc<Mutex<HashMap<String, mpsc::UnboundedSender<()>>>>,
}

impl AcpSwarmManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn resolve_permission(
        &self,
        thread_id: &str,
        request_id: &str,
        outcome: &str,
        option_id: Option<&str>,
    ) -> bool {
        let pending = {
            let mut guard = match self.pending_permissions.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            match guard.get(request_id) {
                Some(entry) if entry.thread_id == thread_id => guard.remove(request_id),
                _ => None,
            }
        };

        if let Some(entry) = pending {
            entry
                .tx
                .send(AcpPermissionDecision {
                    outcome: outcome.to_string(),
                    option_id: option_id.map(|s| s.to_string()),
                })
                .is_ok()
        } else {
            false
        }
    }

    pub fn cancel_thread(&self, thread_id: &str) -> bool {
        let sender = {
            let guard = match self.cancel_senders.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            guard.get(thread_id).cloned()
        };

        if let Some(tx) = sender {
            tx.send(()).is_ok()
        } else {
            false
        }
    }

    fn register_permission(
        &self,
        thread_id: &str,
        request_id: &str,
    ) -> oneshot::Receiver<AcpPermissionDecision> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut guard) = self.pending_permissions.lock() {
            guard.insert(
                request_id.to_string(),
                PendingPermission {
                    thread_id: thread_id.to_string(),
                    tx,
                },
            );
        }
        rx
    }

    fn remove_permission(&self, request_id: &str) {
        if let Ok(mut guard) = self.pending_permissions.lock() {
            guard.remove(request_id);
        }
    }

    fn register_cancel(&self, thread_id: &str) -> mpsc::UnboundedReceiver<()> {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut guard) = self.cancel_senders.lock() {
            guard.insert(thread_id.to_string(), tx);
        }
        rx
    }

    fn cleanup_thread(&self, thread_id: &str) {
        if let Ok(mut guard) = self.cancel_senders.lock() {
            guard.remove(thread_id);
        }
        if let Ok(mut guard) = self.pending_permissions.lock() {
            guard.retain(|_, v| v.thread_id != thread_id);
        }
    }
}

struct ThreadCleanupGuard {
    manager: AcpSwarmManager,
    thread_id: String,
}

impl Drop for ThreadCleanupGuard {
    fn drop(&mut self) {
        self.manager.cleanup_thread(&self.thread_id);
    }
}

fn sanitize_yaml_string(s: &str) -> String {
    let single_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    single_line.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Syncs participant bots to workspace-local `.agents/skills/clankers-<worker_slug>/SKILL.md`
/// files. NEVER writes to `.agents/agents/` so Antigravity stays at 1x default-agent quota rate.
pub fn sync_thread_bots_to_skills(
    workspace_dir: &Path,
    bots: &[Bot],
    db: &Database,
) -> Result<Vec<(String, String, PathBuf)>, String> {
    let skills_root = workspace_dir.join(".agents").join("skills");
    let mut synced = Vec::with_capacity(bots.len());

    for bot in bots {
        let worker_slug = crate::orchestrator::slugify(&bot.name);
        let skill_dir_name = format!("clankers-{}", worker_slug);
        let skill_dir = skills_root.join(&skill_dir_name);
        fs::create_dir_all(&skill_dir).map_err(|e| {
            format!(
                "Failed to create skill directory {}: {e}",
                skill_dir.display()
            )
        })?;

        let raw_desc = if bot.description.trim().is_empty() {
            format!("Clankers specialist role for {}", bot.name)
        } else {
            bot.description.trim().to_string()
        };
        let escaped_desc = sanitize_yaml_string(&raw_desc);

        let mut content = format!(
            "---\nname: {skill_dir_name}\ndescription: \"{escaped_desc}\"\n---\n\n# {}\n",
            bot.name
        );

        if !bot.system_prompt.trim().is_empty() {
            content.push('\n');
            content.push_str(bot.system_prompt.trim());
            content.push('\n');
        }

        let bot_skills = db.list_skills(&bot.id).unwrap_or_default();
        let enabled_skills: Vec<_> = bot_skills.into_iter().filter(|s| s.enabled).collect();
        if !enabled_skills.is_empty() {
            content.push_str("\n## Clankers Skills\n");
            for sk in enabled_skills {
                content.push_str(&format!("\n### {}\n", sk.name.trim()));
                if !sk.description.trim().is_empty() {
                    content.push_str(&format!("{}\n", sk.description.trim()));
                }
                if !sk.instructions.trim().is_empty() {
                    content.push_str(&format!("\n{}\n", sk.instructions.trim()));
                }
            }
        }

        let skill_path = skill_dir.join("SKILL.md");
        fs::write(&skill_path, content)
            .map_err(|e| format!("Failed to write {}: {e}", skill_path.display()))?;

        synced.push((bot.id.clone(), worker_slug, skill_path));
    }

    Ok(synced)
}

async fn emit_event(tx: &mpsc::Sender<Result<Event, Infallible>>, ev: ThreadStreamEvent) -> bool {
    let data = serde_json::to_string(&ev).unwrap_or_default();
    tx.send(Ok(Event::default().data(data))).await.is_ok()
}

async fn send_jsonrpc(stdin: &mut tokio::process::ChildStdin, msg: &Value) -> Result<(), String> {
    let mut line = serde_json::to_string(msg).map_err(|e| format!("Serialize JSON-RPC: {e}"))?;
    line.push('\n');
    stdin
        .write_all(line.as_bytes())
        .await
        .map_err(|e| format!("Write to ACP stdin failed: {e}"))?;
    stdin
        .flush()
        .await
        .map_err(|e| format!("Flush ACP stdin failed: {e}"))?;
    Ok(())
}

fn jsonrpc_id_matches(v: &Value, expected: u64) -> bool {
    v.get("id").and_then(|id| id.as_u64()) == Some(expected)
        || v.get("id").and_then(|id| id.as_i64()) == Some(expected as i64)
}

async fn read_acp_response(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    expected_id: u64,
    timeout: Duration,
) -> Result<Value, String> {
    tokio::time::timeout(timeout, async {
        while let Ok(Some(line)) = lines.next_line().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if jsonrpc_id_matches(&v, expected_id) && v.get("method").is_none() {
                return Ok(v);
            }
        }
        Err("Antigravity ACP process ended unexpectedly".to_string())
    })
    .await
    .map_err(|_| format!("Timed out waiting for ACP response (id={expected_id})"))?
}

fn extract_acp_chunk_texts(content: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(obj) = content.as_object() {
        let block_type = obj.get("type").and_then(|t| t.as_str()).unwrap_or("text");
        if block_type == "text" {
            if let Some(text) = obj.get("text").and_then(|t| t.as_str()) {
                if !text.is_empty() {
                    out.push(text.to_string());
                }
            }
        }
    } else if let Some(arr) = content.as_array() {
        for item in arr {
            out.extend(extract_acp_chunk_texts(item));
        }
    } else if let Some(s) = content.as_str() {
        if !s.is_empty() {
            out.push(s.to_string());
        }
    }
    out
}

fn resolve_thread_cwd(
    thread: &Thread,
    participant_bots: &[Bot],
    settings: &AppSettings,
) -> PathBuf {
    if let Some(ref d) = thread.acp_working_dir {
        let trimmed = d.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
        }
    }
    for proj in &thread.projects {
        let trimmed = proj.path.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return p;
            }
        }
    }
    if let Some(first_bot) = participant_bots.first() {
        if let Some(ref d) = first_bot.working_dir {
            let trimmed = d.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.is_dir() {
                    return p;
                }
            }
        }
    }
    let agy_dir = settings.antigravity_working_dir.trim();
    if !agy_dir.is_empty() {
        let p = PathBuf::from(agy_dir);
        if p.is_dir() {
            return p;
        }
    }
    env::current_dir()
        .ok()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn is_tech_lead_bot(bot: &Bot) -> bool {
    bot.id == "bot-tech-lead"
        || bot.id == "bot-antigravity"
        || crate::orchestrator::slugify(&bot.name) == "tech-lead"
}

fn is_builder_bot(bot: &Bot) -> bool {
    bot.id == "bot-builder"
        || bot.id == "bot-claude-code"
        || crate::orchestrator::slugify(&bot.name) == "builder"
}

pub(crate) fn resolve_antigravity_model_for_bot(bot: &Bot, settings: &AppSettings) -> String {
    if let Some(m) = bot
        .antigravity_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return m.to_string();
    }
    if is_tech_lead_bot(bot) {
        return "pro".to_string();
    }
    if is_builder_bot(bot) {
        return "flash".to_string();
    }
    let global = settings.antigravity_model.trim();
    if !global.is_empty() {
        return global.to_string();
    }
    String::new()
}

fn resolve_coordinator_antigravity_model(participant_bots: &[Bot], settings: &AppSettings) -> String {
    if let Some(lead) = participant_bots
        .iter()
        .find(|b| b.role == "chief_of_staff")
        .and_then(|b| {
            b.antigravity_model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
    {
        return lead.to_string();
    }
    settings.antigravity_model.trim().to_string()
}

fn match_acp_available_model(session_resp: &Value, desired: &str) -> Option<String> {
    let desired_trimmed = desired.trim();
    if desired_trimmed.is_empty() {
        return None;
    }
    let models_obj = session_resp.get("result").and_then(|r| r.get("models"))?;
    let arr = models_obj
        .get("availableModels")
        .and_then(|a| a.as_array())?;
    if arr.is_empty() {
        return None;
    }

    let desired_lower = desired_trimmed.to_lowercase();
    let matched = arr
        .iter()
        .filter_map(|item| item.get("modelId").and_then(|id| id.as_str()))
        .find(|id| id.eq_ignore_ascii_case(desired_trimmed))
        .or_else(|| {
            arr.iter()
                .find(|item| {
                    item.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| n.eq_ignore_ascii_case(desired_trimmed))
                        .unwrap_or(false)
                })
                .and_then(|item| item.get("modelId").and_then(|id| id.as_str()))
        })
        .or_else(|| {
            arr.iter()
                .filter_map(|item| item.get("modelId").and_then(|id| id.as_str()))
                .find(|id| id.to_lowercase().contains(&desired_lower))
        })?
        .to_string();

    if let Some(cur) = models_obj
        .get("currentModelId")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if cur.eq_ignore_ascii_case(&matched) {
            return None;
        }
    }

    Some(matched)
}

#[cfg(test)]
fn build_turn1_prompt(
    user_content: &str,
    synced_skills: &[(String, String, PathBuf)],
    workspace_dir: &Path,
    projects: &[Project],
) -> String {
    build_turn1_prompt_with_context(
        user_content,
        synced_skills,
        workspace_dir,
        projects,
        &[],
        &HashMap::new(),
        None,
    )
}

fn build_turn1_prompt_with_context(
    user_content: &str,
    synced_skills: &[(String, String, PathBuf)],
    workspace_dir: &Path,
    projects: &[Project],
    participant_bots: &[Bot],
    bot_models: &HashMap<String, String>,
    prior_context: Option<&str>,
) -> String {
    let mut prompt = format!("/swarm {}", user_content.trim());
    if let Some(ctx) = prior_context {
        let trimmed = ctx.trim();
        if !trimmed.is_empty() {
            prompt.push_str("\n\nPrior thread context (earlier messages before switching to Antigravity):\n");
            prompt.push_str(trimmed);
        }
    }
    if !projects.is_empty() {
        prompt.push_str("\n\nThread Projects (Workspaces):");
        for (idx, p) in projects.iter().enumerate() {
            let tag = if idx == 0 { " (primary)" } else { "" };
            if p.description.trim().is_empty() {
                prompt.push_str(&format!("\n- {}{}: {}", p.name, tag, p.path));
            } else {
                prompt.push_str(&format!(
                    "\n- {}{}: {} — {}",
                    p.name,
                    tag,
                    p.path,
                    p.description.trim()
                ));
            }
        }
    }
    if !synced_skills.is_empty() {
        prompt.push_str("\n\nSwarm roster & workspace skills:");
        for (bot_id, slug, skill_path) in synced_skills {
            let rel_path = skill_path
                .strip_prefix(workspace_dir)
                .unwrap_or(skill_path)
                .to_string_lossy();
            if let Some(model) = bot_models.get(bot_id).filter(|m| !m.trim().is_empty()) {
                prompt.push_str(&format!(
                    "\n- @{} ({}) [preferred model: {}]",
                    slug,
                    rel_path,
                    model.trim()
                ));
            } else {
                prompt.push_str(&format!("\n- @{} ({})", slug, rel_path));
            }
        }
    }
    let tech_lead_entry = synced_skills.iter().find(|(bot_id, slug, _)| {
        participant_bots
            .iter()
            .find(|b| b.id == *bot_id)
            .map(is_tech_lead_bot)
            .unwrap_or_else(|| slug == "tech-lead")
    });
    let builder_entry = synced_skills.iter().find(|(bot_id, slug, _)| {
        participant_bots
            .iter()
            .find(|b| b.id == *bot_id)
            .map(is_builder_bot)
            .unwrap_or_else(|| slug == "builder")
    });
    if let (Some((tl_id, tl_slug, _)), Some((b_id, b_slug, _))) = (tech_lead_entry, builder_entry)
    {
        let tl_model = bot_models
            .get(tl_id)
            .map(String::as_str)
            .filter(|m| !m.trim().is_empty())
            .unwrap_or("pro");
        let b_model = bot_models
            .get(b_id)
            .map(String::as_str)
            .filter(|m| !m.trim().is_empty())
            .unwrap_or("flash");
        prompt.push_str(&format!(
            "\n\nPlan-Execute Orchestration Protocol (Antigravity-style):\n\
             - Run `@{tl_slug}` as the **Planner & Reviewer** on the stronger model (`{tl_model}`, read-only investigation, `workspace: \"inherit\"`). Have `@{tl_slug}` inspect the codebase, make architecture/API/order-of-work decisions, and post an ordered implementation & verification plan (exact files, changes, verification commands, pitfalls, and explicit `Re-plan if:` triggers) to the board.\n\
             - Run `@{b_slug}` as the **Executor** on the faster model (`{b_model}`, `workspace: \"share\"` when editing code). Have `@{b_slug}` carry out `@{tl_slug}`'s plan strictly step-by-step without improvising, run the verification commands, and hand back to `@{tl_slug}` when all steps are done, at review checkpoints, or whenever a `Re-plan if:` condition triggers (e.g., a step fails twice or an assumption breaks).\n\
             - Have `@{tl_slug}` review `@{b_slug}`'s diff and verification results before concluding, issuing a revised/remaining plan if needed or signing off once verified.\n\
             - When spawning workers with `swarm add`, pass each worker's preferred model from the roster above (`{tl_model}` for `@{tl_slug}`, `{b_model}` for `@{b_slug}`)."
        ));
    }
    prompt.push_str(
        "\n\nThe user only sees concise status updates and decisions that need their input (raw bot-to-bot chatter is hidden). Keep your final response to a crisp status update, and list any choices or questions needing user input under a `### Open Decisions` heading using `- **Title**: summary` bullets.",
    );
    prompt.push_str("\n\n");
    prompt.push_str(crate::artifacts::ARTIFACT_PROMPT_HINT);
    prompt.push_str(
        "\n\nWhen finished, kill all spawned workers (including monitor) before concluding.",
    );
    prompt
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BoardEntry {
    seq: u64,
    agent: String,
    text: String,
}

fn parse_board_jsonl_content(raw: &str) -> Vec<BoardEntry> {
    let mut entries = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let Some(seq) = v.get("seq").and_then(|s| s.as_u64()) else {
            continue;
        };
        let Some(agent) = v.get("agent").and_then(|a| a.as_str()) else {
            continue;
        };
        let text = v
            .get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        entries.push(BoardEntry {
            seq,
            agent: agent.to_string(),
            text,
        });
    }
    entries
}

fn resolve_swarm_dir(session_id: &str) -> Option<PathBuf> {
    if let Ok(override_dir) = env::var("CLANKERS_SWARM_BOARD_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            let base = PathBuf::from(trimmed);
            let candidates = [
                base.join(session_id)
                    .join(".system_generated")
                    .join("swarm"),
                base.join(session_id),
                base,
            ];
            for cand in candidates {
                if cand.join("board.jsonl").is_file() || cand.join("members.json").is_file() {
                    return Some(cand);
                }
            }
            return None;
        }
    }

    let home = dirs::home_dir()?;
    let candidates = [
        home.join(".gemini")
            .join("antigravity")
            .join("brain")
            .join(session_id)
            .join(".system_generated")
            .join("swarm"),
        home.join(".gemini")
            .join("antigravity-cli")
            .join("brain")
            .join(session_id)
            .join(".system_generated")
            .join("swarm"),
    ];
    candidates
        .into_iter()
        .find(|d| d.join("board.jsonl").is_file() || d.join("members.json").is_file())
}

fn resolve_board_jsonl_path(session_id: &str) -> Option<PathBuf> {
    if let Ok(override_dir) = env::var("CLANKERS_SWARM_BOARD_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            let base = PathBuf::from(trimmed);
            let candidates = [
                base.join(session_id)
                    .join(".system_generated")
                    .join("swarm")
                    .join("board.jsonl"),
                base.join(session_id).join("board.jsonl"),
                base.join("board.jsonl"),
            ];
            for cand in candidates {
                if cand.is_file() {
                    return Some(cand);
                }
            }
            return None;
        }
    }

    let home = dirs::home_dir()?;
    let candidates = [
        home.join(".gemini")
            .join("antigravity")
            .join("brain")
            .join(session_id)
            .join(".system_generated")
            .join("swarm")
            .join("board.jsonl"),
        home.join(".gemini")
            .join("antigravity-cli")
            .join("brain")
            .join(session_id)
            .join(".system_generated")
            .join("swarm")
            .join("board.jsonl"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn humanize_agent_name(agent: &str) -> String {
    let words: Vec<String> = agent
        .split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        agent.trim().to_string()
    } else {
        words.join(" ")
    }
}

fn coordinator_working_bot() -> WorkingBot {
    WorkingBot {
        id: COORDINATOR_BOT_ID.to_string(),
        bot_id: Some(COORDINATOR_BOT_ID.to_string()),
        name: COORDINATOR_BOT_NAME.to_string(),
        shape: COORDINATOR_BOT_SHAPE.to_string(),
        color: COORDINATOR_BOT_COLOR.to_string(),
        provider: Some("antigravity".to_string()),
        status: "working".to_string(),
        activity: None,
    }
}

fn truncate_activity(raw: &str, max_chars: usize) -> Option<String> {
    let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return None;
    }
    if clean.chars().count() > max_chars {
        let clipped: String = clean.chars().take(max_chars.saturating_sub(1)).collect();
        Some(format!("{}…", clipped.trim_end()))
    } else {
        Some(clean)
    }
}

fn parse_swarm_working_bots(
    members_raw: &str,
    plan_raw: Option<&str>,
    participant_bots: &[Bot],
) -> Vec<WorkingBot> {
    let Ok(root) = serde_json::from_str::<Value>(members_raw) else {
        return Vec::new();
    };
    let Some(members) = root.get("members").and_then(|m| m.as_object()) else {
        return Vec::new();
    };

    let plan_tasks: HashMap<String, String> = plan_raw
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|v| v.get("tasks").and_then(|t| t.as_object()).cloned())
        .map(|map| {
            map.into_iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
                .collect()
        })
        .unwrap_or_default();

    let mut working_workers: Vec<WorkingBot> = Vec::new();

    for (agent_key, info) in members {
        if info.get("killed").and_then(|b| b.as_bool()) == Some(true) {
            continue;
        }
        if info
            .get("phase")
            .and_then(|s| s.as_str())
            .map(|s| s.eq_ignore_ascii_case("KILLED"))
            .unwrap_or(false)
        {
            continue;
        }
        if info
            .get("desired_state")
            .and_then(|s| s.as_str())
            .map(|s| s.eq_ignore_ascii_case("KILLED"))
            .unwrap_or(false)
        {
            continue;
        }

        let agent_trimmed = agent_key.trim();
        let agent_lower = agent_trimmed.to_lowercase();
        if agent_trimmed.is_empty() || agent_lower.starts_with("monitor") {
            continue;
        }

        let is_coordinator = agent_lower == "coordinator"
            || info.get("role").and_then(|r| r.as_str()) == Some("coordinator");
        if is_coordinator {
            continue;
        }

        let is_working = info
            .get("wake_mode")
            .and_then(|w| w.as_str())
            .map(|w| w.eq_ignore_ascii_case("working"))
            .unwrap_or(false);
        if !is_working {
            continue;
        }

        let activity = plan_tasks
            .get(agent_trimmed)
            .and_then(|t| truncate_activity(t, 110));

        let (bot_id, name, shape, color) =
            if let Some(bot) = match_agent_to_bot(agent_trimmed, participant_bots) {
                let bot_slug = crate::orchestrator::slugify(&bot.name);
                let agent_slug = crate::orchestrator::slugify(agent_trimmed);
                let display_name = if !bot_slug.is_empty()
                    && agent_slug != bot_slug
                    && agent_slug.starts_with(&format!("{bot_slug}-"))
                {
                    let suffix = &agent_slug[bot_slug.len() + 1..];
                    format!("{} ({})", bot.name, suffix)
                } else {
                    bot.name.clone()
                };
                (
                    Some(bot.id.clone()),
                    display_name,
                    bot.shape.clone(),
                    bot.color.clone(),
                )
            } else {
                (
                    None,
                    humanize_agent_name(agent_trimmed),
                    "hexagon".to_string(),
                    "#8b5cf6".to_string(),
                )
            };

        working_workers.push(WorkingBot {
            id: format!("swarm:{}", agent_trimmed),
            bot_id,
            name,
            shape,
            color,
            provider: Some("antigravity".to_string()),
            status: "working".to_string(),
            activity,
        });
    }

    working_workers.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    if !working_workers.is_empty() {
        working_workers
    } else {
        vec![coordinator_working_bot()]
    }
}

async fn poll_swarm_working_bots(
    session_id: &str,
    thread_id: &str,
    participant_bots: &[Bot],
    last_working: &mut Vec<WorkingBot>,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) {
    let Some(swarm_dir) = resolve_swarm_dir(session_id) else {
        return;
    };
    let members_path = swarm_dir.join("members.json");
    let Ok(members_raw) = fs::read_to_string(&members_path) else {
        return;
    };
    let plan_raw = fs::read_to_string(swarm_dir.join("plan.json")).ok();
    let next = parse_swarm_working_bots(&members_raw, plan_raw.as_deref(), participant_bots);
    if !next.is_empty() && next != *last_working {
        *last_working = next.clone();
        let _ = emit_event(
            tx,
            ThreadStreamEvent::WorkingBotsUpdated {
                thread_id: thread_id.to_string(),
                bots: next,
            },
        )
        .await;
    }
}

fn match_agent_to_bot<'a>(agent: &str, bots: &'a [Bot]) -> Option<&'a Bot> {
    let agent_trimmed = agent.trim();
    if agent_trimmed.is_empty() {
        return None;
    }
    let agent_lower = agent_trimmed.to_lowercase();
    let agent_slug = crate::orchestrator::slugify(agent_trimmed);

    // Exact name or slug match
    if let Some(b) = bots.iter().find(|b| {
        b.name.eq_ignore_ascii_case(agent_trimmed)
            || crate::orchestrator::slugify(&b.name) == agent_slug
    }) {
        return Some(b);
    }

    // Numbered worker prefix match (e.g. "builder-1" -> "Builder")
    bots.iter().find(|b| {
        let slug = crate::orchestrator::slugify(&b.name);
        !slug.is_empty() && agent_lower.starts_with(&format!("{slug}-"))
    })
}

async fn poll_and_ingest_board(
    session_id: &str,
    db: &Database,
    thread: &mut Thread,
    participant_bots: &[Bot],
    seen_seqs: &mut HashSet<u64>,
    last_seq: &mut u64,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
) {
    let Some(board_path) = resolve_board_jsonl_path(session_id) else {
        return;
    };
    let Ok(raw) = fs::read_to_string(&board_path) else {
        return;
    };

    let mut max_seen_seq = *last_seq;

    for entry in parse_board_jsonl_content(&raw) {
        if entry.seq <= *last_seq || seen_seqs.contains(&entry.seq) {
            continue;
        }
        seen_seqs.insert(entry.seq);
        if entry.seq > max_seen_seq {
            max_seen_seq = entry.seq;
        }

        let (cleaned_entry_text, entry_artifact_blocks) =
            crate::artifacts::parse_artifact_blocks(&entry.text);
        let signal =
            crate::orchestrator::classify_swarm_board_entry(&entry.agent, &cleaned_entry_text);
        if matches!(signal, crate::orchestrator::SwarmBoardSignal::Drop)
            && entry_artifact_blocks.is_empty()
        {
            continue;
        }

        let (sender_bot_id, sender_name, sender_shape, sender_color) =
            if let Some(bot) = match_agent_to_bot(&entry.agent, participant_bots) {
                (
                    Some(bot.id.clone()),
                    bot.name.clone(),
                    Some(bot.shape.clone()),
                    Some(bot.color.clone()),
                )
            } else {
                (
                    None,
                    entry.agent.clone(),
                    Some("hexagon".to_string()),
                    Some("#8b5cf6".to_string()),
                )
            };

        match signal {
            crate::orchestrator::SwarmBoardSignal::Drop => {
                if !entry_artifact_blocks.is_empty() {
                    let persisted = crate::artifacts::persist_parsed_artifact_blocks(
                        db,
                        "thread",
                        Some(&thread.id),
                        None,
                        sender_bot_id.as_deref(),
                        &entry_artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        let _ = emit_event(
                            tx,
                            ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            },
                        )
                        .await;
                    }
                }
            }
            crate::orchestrator::SwarmBoardSignal::StatusUpdate(sig) => {
                if let Ok(mut msg) = db.insert_thread_message(
                    &thread.id,
                    "bot",
                    sender_bot_id.clone(),
                    &sender_name,
                    sender_shape,
                    sender_color,
                    Some("antigravity".to_string()),
                    &sig.summary,
                    None,
                    vec![],
                    vec![],
                    Some(json!({
                        "kind": "status_update",
                        "status": sig.status,
                        "summary": sig.summary,
                        "swarm_board_seq": entry.seq,
                        "swarm_agent": entry.agent
                    })),
                    true,
                ) {
                    if !entry_artifact_blocks.is_empty() {
                        let persisted = crate::artifacts::persist_parsed_artifact_blocks(
                            db,
                            "thread",
                            Some(&thread.id),
                            Some(&msg.id),
                            sender_bot_id.as_deref(),
                            &entry_artifact_blocks,
                        );
                        for (art, auto_open) in persisted {
                            msg.artifacts.push(art.clone());
                            let _ = emit_event(
                                tx,
                                ThreadStreamEvent::ArtifactCreated {
                                    artifact: art,
                                    auto_open,
                                },
                            )
                            .await;
                        }
                    }
                    if let Ok(Some(updated)) = db.get_thread(&thread.id) {
                        *thread = updated;
                    }
                    let _ = emit_event(
                        tx,
                        ThreadStreamEvent::BotDone {
                            message: msg,
                            thread: thread.clone(),
                        },
                    )
                    .await;
                }
            }
            crate::orchestrator::SwarmBoardSignal::Decisions { decisions, .. } => {
                if let Ok((all_matched, newly_created)) =
                    db.ensure_decisions_from_extracted(&thread.id, None, &decisions, None)
                {
                    if !all_matched.is_empty() {
                        if let Ok(all_decisions) = db.list_thread_decisions(&thread.id, None) {
                            let _ = emit_event(
                                tx,
                                ThreadStreamEvent::DecisionsUpdated {
                                    thread_id: thread.id.clone(),
                                    decisions: all_decisions,
                                },
                            )
                            .await;
                        }
                    }
                    for dec in newly_created {
                        if let Ok(msg) = db.insert_thread_message(
                            &thread.id,
                            "bot",
                            sender_bot_id.clone(),
                            &sender_name,
                            sender_shape.clone(),
                            sender_color.clone(),
                            Some("antigravity".to_string()),
                            &dec.title,
                            None,
                            vec![],
                            vec![],
                            Some(json!({
                                "kind": "decision_needed",
                                "decision_id": dec.id,
                                "decision_title": dec.title,
                                "summary": dec.summary,
                                "status": dec.status,
                                "swarm_board_seq": entry.seq,
                                "swarm_agent": entry.agent
                            })),
                            true,
                        ) {
                            if let Ok(Some(updated)) = db.get_thread(&thread.id) {
                                *thread = updated;
                            }
                            let _ = emit_event(
                                tx,
                                ThreadStreamEvent::BotDone {
                                    message: msg,
                                    thread: thread.clone(),
                                },
                            )
                            .await;
                        }
                    }
                }
            }
        }
    }

    if max_seen_seq > *last_seq {
        *last_seq = max_seen_seq;
        let _ = db.set_thread_acp_board_last_seq(&thread.id, *last_seq);
    }
}

fn parse_permission_request(params: &Value) -> (String, Option<String>, Vec<AcpPermissionOption>) {
    let tool_call = params.get("toolCall");
    let tool_title = tool_call
        .and_then(|tc| tc.get("title"))
        .and_then(|t| t.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Tool Permission")
        .to_string();

    let tool_kind = tool_call
        .and_then(|tc| tc.get("kind"))
        .and_then(|k| k.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let options = params
        .get("options")
        .and_then(|o| o.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let option_id = item
                        .get("optionId")
                        .and_then(|id| id.as_str())?
                        .to_string();
                    let name = item
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or(&option_id)
                        .to_string();
                    let kind = item
                        .get("kind")
                        .and_then(|k| k.as_str())
                        .unwrap_or("allow_once")
                        .to_string();
                    Some(AcpPermissionOption {
                        option_id,
                        name,
                        kind,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    (tool_title, tool_kind, options)
}

pub async fn handle_thread_turn(
    db: Database,
    manager: AcpSwarmManager,
    mut thread: Thread,
    all_bots: Vec<Bot>,
    settings: AppSettings,
    user_content: String,
    tx: mpsc::Sender<Result<Event, Infallible>>,
) {
    let Some(bin) = crate::integrations::resolve_antigravity_cli(&settings) else {
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: "Antigravity CLI (`agy`) not found. Install it and run `agy acp --login` to use Antigravity Swarm threads.".to_string(),
            },
        )
        .await;
        let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
        return;
    };

    // Resolve participant bots in participant order
    let participant_bots: Vec<Bot> = thread
        .participants
        .iter()
        .filter_map(|p| all_bots.iter().find(|b| b.id == p.bot_id).cloned())
        .collect();

    let cwd = resolve_thread_cwd(&thread, &participant_bots, &settings);
    let cwd_str = cwd.to_string_lossy().to_string();

    let synced_skills = match sync_thread_bots_to_skills(&cwd, &participant_bots, &db) {
        Ok(s) => s,
        Err(err) => {
            let _ = emit_event(
                &tx,
                ThreadStreamEvent::Error {
                    bot_id: None,
                    error: format!("Failed to sync swarm skills: {err}"),
                },
            )
            .await;
            let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
            return;
        }
    };

    // Spawn unmodified `agy acp` (NO --agent flag!)
    let perm_mode = crate::models::normalize_antigravity_permission_mode(
        &settings.antigravity_permission_mode,
    );
    let mut cmd = Command::new(&bin);
    cmd.arg("acp");
    if perm_mode == "bypass" && settings.execution_mode != "Off" {
        cmd.arg("--dangerously-skip-permissions");
    }
    let mut added_dirs: HashSet<PathBuf> = HashSet::new();
    added_dirs.insert(cwd.clone());
    for proj in &thread.projects {
        let trimmed = proj.path.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = PathBuf::from(trimmed);
        if p.is_dir() && added_dirs.insert(p.clone()) {
            cmd.arg("--add-dir").arg(trimmed);
        }
    }
    cmd.current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = emit_event(
                &tx,
                ThreadStreamEvent::Error {
                    bot_id: None,
                    error: format!("Failed to spawn `agy acp` ({}): {e}", bin.display()),
                },
            )
            .await;
            let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
            return;
        }
    };

    let Some(mut stdin) = child.stdin.take() else {
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: "Failed to capture `agy acp` stdin".to_string(),
            },
        )
        .await;
        let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: "Failed to capture `agy acp` stdout".to_string(),
            },
        )
        .await;
        let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
        return;
    };
    let stderr = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut err_buf = String::new();
        if let Some(se) = stderr {
            let mut reader = BufReader::new(se).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if !err_buf.is_empty() {
                    err_buf.push('\n');
                }
                err_buf.push_str(&line);
            }
        }
        err_buf
    });

    let mut lines = BufReader::new(stdout).lines();

    // 1. JSON-RPC initialize
    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": 1,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false
            },
            "clientInfo": { "name": "clankers", "version": "1.0.0" }
        }
    });
    if let Err(err) = send_jsonrpc(&mut stdin, &init_req).await {
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: err,
            },
        )
        .await;
        let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
        return;
    }

    let init_resp = match read_acp_response(&mut lines, 1, Duration::from_secs(15)).await {
        Ok(r) => r,
        Err(err) => {
            let _ = emit_event(
                &tx,
                ThreadStreamEvent::Error {
                    bot_id: None,
                    error: format!("ACP initialize failed: {err}"),
                },
            )
            .await;
            let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
            return;
        }
    };
    if let Some(err) = init_resp.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("ACP initialize error");
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: format!("ACP initialize failed: {msg}"),
            },
        )
        .await;
        let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
        return;
    }

    // 2. Session resume or new
    let mut next_rpc_id: u64 = 2;
    let mut is_resumed = false;
    let mut session_id = String::new();

    if let Some(existing_sid) = thread
        .acp_session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let resume_id = next_rpc_id;
        next_rpc_id += 1;
        let resume_req = json!({
            "jsonrpc": "2.0",
            "id": resume_id,
            "method": "session/resume",
            "params": {
                "sessionId": existing_sid,
                "cwd": cwd_str
            }
        });
        if send_jsonrpc(&mut stdin, &resume_req).await.is_ok() {
            if let Ok(resp) = read_acp_response(&mut lines, resume_id, Duration::from_secs(15)).await
            {
                if resp.get("error").is_none() {
                    is_resumed = true;
                    session_id = resp
                        .get("result")
                        .and_then(|r| r.get("sessionId"))
                        .and_then(|s| s.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(existing_sid)
                        .to_string();
                }
            }
        }
    }

    if !is_resumed {
        let new_id = next_rpc_id;
        next_rpc_id += 1;
        let new_req = json!({
            "jsonrpc": "2.0",
            "id": new_id,
            "method": "session/new",
            "params": {
                "cwd": cwd_str,
                "mcpServers": []
            }
        });
        if let Err(err) = send_jsonrpc(&mut stdin, &new_req).await {
            let _ = emit_event(
                &tx,
                ThreadStreamEvent::Error {
                    bot_id: None,
                    error: err,
                },
            )
            .await;
            let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
            return;
        }

        let session_resp = match read_acp_response(&mut lines, new_id, Duration::from_secs(15)).await
        {
            Ok(r) => r,
            Err(err) => {
                let _ = emit_event(
                    &tx,
                    ThreadStreamEvent::Error {
                        bot_id: None,
                        error: format!("ACP session/new failed: {err}"),
                    },
                )
                .await;
                let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
                return;
            }
        };

        if let Some(err) = session_resp.get("error") {
            let msg = err
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("ACP session/new error");
            let _ = emit_event(
                &tx,
                ThreadStreamEvent::Error {
                    bot_id: None,
                    error: format!(
                        "ACP session/new failed: {msg}. Ensure you are signed in via `agy acp --login`."
                    ),
                },
            )
            .await;
            let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
            return;
        }

        let Some(sid) = session_resp
            .get("result")
            .and_then(|r| r.get("sessionId"))
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            let _ = emit_event(
                &tx,
                ThreadStreamEvent::Error {
                    bot_id: None,
                    error: "ACP session/new did not return a sessionId".to_string(),
                },
            )
            .await;
            let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
            return;
        };

        session_id = sid.to_string();
        let _ = db.set_thread_acp_session(&thread.id, &session_id);
        thread.acp_session_id = Some(session_id.clone());
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::AcpSessionReady {
                thread_id: thread.id.clone(),
                session_id: session_id.clone(),
            },
        )
        .await;

        // 2b. Best-effort session/set_mode for configured Antigravity permission mode
        let perm_mode = crate::models::normalize_antigravity_permission_mode(
            &settings.antigravity_permission_mode,
        );
        if matches!(perm_mode.as_str(), "accept-edits" | "auto" | "plan") {
            let set_mode_rpc_id = next_rpc_id;
            next_rpc_id += 1;
            let set_mode_req = json!({
                "jsonrpc": "2.0",
                "id": set_mode_rpc_id,
                "method": "session/set_mode",
                "params": {
                    "sessionId": session_id,
                    "modeId": perm_mode
                }
            });
            if send_jsonrpc(&mut stdin, &set_mode_req).await.is_ok() {
                let _ =
                    read_acp_response(&mut lines, set_mode_rpc_id, Duration::from_secs(5)).await;
            }
        }

        // 2c. Best-effort session/set_model for coordinator default Antigravity model
        let desired_model = resolve_coordinator_antigravity_model(&participant_bots, &settings);
        if let Some(model_id) = match_acp_available_model(&session_resp, &desired_model) {
            let set_model_rpc_id = next_rpc_id;
            next_rpc_id += 1;
            let set_model_req = json!({
                "jsonrpc": "2.0",
                "id": set_model_rpc_id,
                "method": "session/set_model",
                "params": {
                    "sessionId": session_id,
                    "modelId": model_id
                }
            });
            if send_jsonrpc(&mut stdin, &set_model_req).await.is_ok() {
                let _ = read_acp_response(&mut lines, set_model_rpc_id, Duration::from_secs(5)).await;
            }
        }
    }

    // 3. Prompt construction (Turn 1: /swarm + roster + prior context; Turn 2+: raw user_content verbatim)
    let prompt_text = if is_resumed {
        user_content.clone()
    } else {
        let mut bot_models: HashMap<String, String> = HashMap::new();
        for b in &participant_bots {
            let m = resolve_antigravity_model_for_bot(b, &settings);
            if !m.is_empty() {
                bot_models.insert(b.id.clone(), m);
            }
        }
        let prior_context = db.list_thread_messages(&thread.id).ok().and_then(|msgs| {
            // Exclude the just-inserted latest user message (last entry)
            let prior_slice = if msgs.len() > 1 {
                &msgs[..msgs.len() - 1]
            } else {
                &[]
            };
            let lines: Vec<String> = prior_slice
                .iter()
                .filter(|m| m.sender_type != "system" && !m.content.trim().is_empty())
                .rev()
                .take(12)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|m| {
                    let body = m.content.trim();
                    let snippet: String = body.chars().take(400).collect();
                    format!("[{}]: {}", m.sender_name, snippet)
                })
                .collect();
            if lines.is_empty() {
                None
            } else {
                Some(lines.join("\n"))
            }
        });
        build_turn1_prompt_with_context(
            &user_content,
            &synced_skills,
            &cwd,
            &thread.projects,
            &participant_bots,
            &bot_models,
            prior_context.as_deref(),
        )
    };

    let prompt_rpc_id = next_rpc_id;
    let prompt_req = json!({
        "jsonrpc": "2.0",
        "id": prompt_rpc_id,
        "method": "session/prompt",
        "params": {
            "sessionId": session_id,
            "prompt": [{ "type": "text", "text": prompt_text }]
        }
    });

    if let Err(err) = send_jsonrpc(&mut stdin, &prompt_req).await {
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: err,
            },
        )
        .await;
        let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
        return;
    }

    // Register cancel channel + cleanup guard
    let mut cancel_rx = manager.register_cancel(&thread.id);
    let _cleanup_guard = ThreadCleanupGuard {
        manager: manager.clone(),
        thread_id: thread.id.clone(),
    };

    // Emit BotThinking & initial WorkingBotsUpdated for the Antigravity coordinator
    let _ = emit_event(
        &tx,
        ThreadStreamEvent::BotThinking {
            bot_id: COORDINATOR_BOT_ID.to_string(),
            bot_name: COORDINATOR_BOT_NAME.to_string(),
            bot_shape: COORDINATOR_BOT_SHAPE.to_string(),
            bot_color: COORDINATOR_BOT_COLOR.to_string(),
            bot_provider: Some("antigravity".to_string()),
        },
    )
    .await;

    let mut last_working_bots = vec![coordinator_working_bot()];
    let _ = emit_event(
        &tx,
        ThreadStreamEvent::WorkingBotsUpdated {
            thread_id: thread.id.clone(),
            bots: last_working_bots.clone(),
        },
    )
    .await;

    let mut seen_seqs: HashSet<u64> = db
        .list_thread_swarm_board_seqs(&thread.id)
        .unwrap_or_default();
    let mut last_seq: u64 = db
        .get_thread_acp_board_last_seq(&thread.id)
        .unwrap_or(0);
    if let Some(&max_from_msgs) = seen_seqs.iter().max() {
        if max_from_msgs > last_seq {
            last_seq = max_from_msgs;
        }
    }
    let mut board_interval = tokio::time::interval(Duration::from_millis(BOARD_POLL_INTERVAL_MS));
    board_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    let mut coordinator_reply = String::new();
    let mut art_filter = crate::artifacts::ArtifactBlockStreamFilter::new();
    let mut prompt_err: Option<String> = None;
    let mut cancelled = false;
    let mut deadline = tokio::time::Instant::now() + Duration::from_secs(ACP_TURN_TIMEOUT_SECS);

    loop {
        tokio::select! {
            line_res = lines.next_line() => {
                let line = match line_res {
                    Ok(Some(l)) => l,
                    Ok(None) => break,
                    Err(e) => {
                        prompt_err = Some(format!("ACP stdout read error: {e}"));
                        break;
                    }
                };

                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };

                // Final response to session/prompt
                if jsonrpc_id_matches(&v, prompt_rpc_id) && v.get("method").is_none() {
                    if let Some(err) = v.get("error") {
                        let msg = err
                            .get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("ACP session/prompt failed");
                        if !cancelled {
                            prompt_err = Some(msg.to_string());
                        }
                    }
                    break;
                }

                let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
                if method == "session/update" {
                    if let Some(update) = v.get("params").and_then(|p| p.get("update")) {
                        let kind = update
                            .get("sessionUpdate")
                            .and_then(|s| s.as_str())
                            .unwrap_or("");
                        if kind == "agent_message_chunk" {
                            if let Some(content) = update.get("content") {
                                for text in extract_acp_chunk_texts(content) {
                                    coordinator_reply.push_str(&text);
                                    let visible = art_filter.push(&text);
                                    if !visible.is_empty()
                                        && !emit_event(
                                            &tx,
                                            ThreadStreamEvent::BotDelta {
                                                bot_id: COORDINATOR_BOT_ID.to_string(),
                                                text: visible,
                                            },
                                        )
                                        .await
                                    {
                                        let _ = child.kill().await;
                                        return;
                                    }
                                }
                            }
                        }
                    }
                    continue;
                }

                // Agent-initiated JSON-RPC request (has both `id` and `method`)
                if let Some(rpc_req_id) = v.get("id") {
                    if !method.is_empty() {
                        if method == "session/request_permission" {
                            let params = v.get("params").unwrap_or(&Value::Null);
                            let (tool_title, tool_kind, options) = parse_permission_request(params);
                            let request_id = format!("perm-{}", Uuid::new_v4());
                            let mut perm_rx = manager.register_permission(&thread.id, &request_id);

                            let _ = emit_event(
                                &tx,
                                ThreadStreamEvent::PermissionRequest {
                                    request_id: request_id.clone(),
                                    thread_id: thread.id.clone(),
                                    tool_title,
                                    tool_kind,
                                    options,
                                },
                            )
                            .await;

                            let (resolved_outcome, outcome_json) = loop {
                                tokio::select! {
                                    res = &mut perm_rx => {
                                        match res {
                                            Ok(decision) => {
                                                let outcome_val = if decision.outcome == "selected" {
                                                    if let Some(opt_id) = decision.option_id {
                                                        json!({ "outcome": "selected", "optionId": opt_id })
                                                    } else {
                                                        json!({ "outcome": "cancelled" })
                                                    }
                                                } else {
                                                    json!({ "outcome": "cancelled" })
                                                };
                                                break (decision.outcome, outcome_val);
                                            }
                                            Err(_) => {
                                                break ("cancelled".to_string(), json!({ "outcome": "cancelled" }));
                                            }
                                        }
                                    }
                                    Some(()) = cancel_rx.recv(), if !cancelled => {
                                        cancelled = true;
                                        manager.remove_permission(&request_id);
                                        let _ = send_jsonrpc(
                                            &mut stdin,
                                            &json!({
                                                "jsonrpc": "2.0",
                                                "method": "session/cancel",
                                                "params": { "sessionId": session_id }
                                            }),
                                        )
                                        .await;
                                        deadline = tokio::time::Instant::now() + Duration::from_secs(5);
                                        break ("cancelled".to_string(), json!({ "outcome": "cancelled" }));
                                    }
                                    _ = board_interval.tick() => {
                                        poll_and_ingest_board(
                                            &session_id,
                                            &db,
                                            &mut thread,
                                            &participant_bots,
                                            &mut seen_seqs,
                                            &mut last_seq,
                                            &tx,
                                        )
                                        .await;
                                        poll_swarm_working_bots(
                                            &session_id,
                                            &thread.id,
                                            &participant_bots,
                                            &mut last_working_bots,
                                            &tx,
                                        )
                                        .await;
                                    }
                                    _ = tokio::time::sleep_until(deadline) => {
                                        manager.remove_permission(&request_id);
                                        prompt_err = Some("Timed out waiting for permission decision".to_string());
                                        break ("cancelled".to_string(), json!({ "outcome": "cancelled" }));
                                    }
                                }
                            };

                            let _ = emit_event(
                                &tx,
                                ThreadStreamEvent::PermissionResolved {
                                    request_id,
                                    outcome: resolved_outcome,
                                },
                            )
                            .await;

                            let _ = send_jsonrpc(
                                &mut stdin,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": rpc_req_id,
                                    "result": { "outcome": outcome_json }
                                }),
                            )
                            .await;
                        } else {
                            let _ = send_jsonrpc(
                                &mut stdin,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": rpc_req_id,
                                    "error": { "code": -32601, "message": "Method not supported by client" }
                                }),
                            )
                            .await;
                        }
                    }
                }
            }
            Some(()) = cancel_rx.recv(), if !cancelled => {
                cancelled = true;
                let _ = send_jsonrpc(
                    &mut stdin,
                    &json!({
                        "jsonrpc": "2.0",
                        "method": "session/cancel",
                        "params": { "sessionId": session_id }
                    }),
                )
                .await;
                deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            }
            _ = board_interval.tick() => {
                poll_and_ingest_board(
                    &session_id,
                    &db,
                    &mut thread,
                    &participant_bots,
                    &mut seen_seqs,
                    &mut last_seq,
                    &tx,
                )
                .await;
                poll_swarm_working_bots(
                    &session_id,
                    &thread.id,
                    &participant_bots,
                    &mut last_working_bots,
                    &tx,
                )
                .await;
            }
            _ = tokio::time::sleep_until(deadline) => {
                if !cancelled {
                    prompt_err = Some(format!(
                        "Timed out waiting for Antigravity Swarm turn ({ACP_TURN_TIMEOUT_SECS}s)"
                    ));
                }
                break;
            }
        }
    }

    // Final board.jsonl sweep at turn end
    poll_and_ingest_board(
        &session_id,
        &db,
        &mut thread,
        &participant_bots,
        &mut seen_seqs,
        &mut last_seq,
        &tx,
    )
    .await;

    // Cleanly shut down `agy acp` subprocess
    drop(stdin);
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
    let _ = child.kill().await;
    let stderr_text = stderr_task.await.unwrap_or_default();

    let tail = art_filter.finish();
    if !tail.is_empty() {
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::BotDelta {
                bot_id: COORDINATOR_BOT_ID.to_string(),
                text: tail,
            },
        )
        .await;
    }

    // Persist coordinator status update and/or decision_needed cards if non-empty
    if !coordinator_reply.trim().is_empty() {
        let (stripped_reply, coord_artifact_blocks) =
            crate::artifacts::parse_artifact_blocks(&coordinator_reply);
        let extracted = crate::orchestrator::extract_decisions_from_markdown(&stripped_reply);
        let cleaned = crate::orchestrator::strip_decision_sections(&stripped_reply);
        let sig =
            crate::orchestrator::extract_status_summary(&stripped_reply, COORDINATOR_BOT_NAME);

        let mut status_msg_id: Option<String> = None;
        if !cleaned.trim().is_empty() || extracted.is_empty() || !coord_artifact_blocks.is_empty() {
            let status_text = if cleaned.trim().chars().count() <= 320 && !cleaned.trim().is_empty()
            {
                cleaned.trim().to_string()
            } else if !sig.summary.is_empty() {
                sig.summary.clone()
            } else if !coord_artifact_blocks.is_empty() {
                "Shared an artifact in the Viewer.".to_string()
            } else {
                stripped_reply.trim().to_string()
            };
            if let Ok(mut msg) = db.insert_thread_message(
                &thread.id,
                "bot",
                Some(COORDINATOR_BOT_ID.to_string()),
                COORDINATOR_BOT_NAME,
                Some(COORDINATOR_BOT_SHAPE.to_string()),
                Some(COORDINATOR_BOT_COLOR.to_string()),
                Some("antigravity".to_string()),
                &status_text,
                None,
                vec![],
                vec![],
                Some(json!({
                    "kind": "status_update",
                    "status": sig.status,
                    "summary": status_text,
                    "swarm_agent": "coordinator",
                    "acp_session_id": session_id
                })),
                true,
            ) {
                status_msg_id = Some(msg.id.clone());
                if !coord_artifact_blocks.is_empty() {
                    let persisted = crate::artifacts::persist_parsed_artifact_blocks(
                        &db,
                        "thread",
                        Some(&thread.id),
                        Some(&msg.id),
                        Some(COORDINATOR_BOT_ID),
                        &coord_artifact_blocks,
                    );
                    for (art, auto_open) in persisted {
                        msg.artifacts.push(art.clone());
                        let _ = emit_event(
                            &tx,
                            ThreadStreamEvent::ArtifactCreated {
                                artifact: art,
                                auto_open,
                            },
                        )
                        .await;
                    }
                }
                if let Ok(Some(updated)) = db.get_thread(&thread.id) {
                    thread = updated;
                }
                let _ = emit_event(
                    &tx,
                    ThreadStreamEvent::BotDone {
                        message: msg,
                        thread: thread.clone(),
                    },
                )
                .await;
            }
        }

        if !extracted.is_empty() {
            if let Ok((all_matched, newly_created)) = db.ensure_decisions_from_extracted(
                &thread.id,
                status_msg_id.as_deref(),
                &extracted,
                None,
            ) {
                if !all_matched.is_empty() {
                    if let Ok(all_decisions) = db.list_thread_decisions(&thread.id, None) {
                        let _ = emit_event(
                            &tx,
                            ThreadStreamEvent::DecisionsUpdated {
                                thread_id: thread.id.clone(),
                                decisions: all_decisions,
                            },
                        )
                        .await;
                    }
                }
                for dec in newly_created {
                    if let Ok(msg) = db.insert_thread_message(
                        &thread.id,
                        "bot",
                        Some(COORDINATOR_BOT_ID.to_string()),
                        COORDINATOR_BOT_NAME,
                        Some(COORDINATOR_BOT_SHAPE.to_string()),
                        Some(COORDINATOR_BOT_COLOR.to_string()),
                        Some("antigravity".to_string()),
                        &dec.title,
                        status_msg_id.clone(),
                        vec![],
                        vec![],
                        Some(json!({
                            "kind": "decision_needed",
                            "decision_id": dec.id,
                            "decision_title": dec.title,
                            "summary": dec.summary,
                            "status": dec.status,
                            "swarm_agent": "coordinator",
                            "acp_session_id": session_id
                        })),
                        true,
                    ) {
                        if let Ok(Some(updated)) = db.get_thread(&thread.id) {
                            thread = updated;
                        }
                        let _ = emit_event(
                            &tx,
                            ThreadStreamEvent::BotDone {
                                message: msg,
                                thread: thread.clone(),
                            },
                        )
                        .await;
                    }
                }
            }
        }
    }

    if let Some(mut err) = prompt_err {
        if !stderr_text.trim().is_empty() {
            err.push_str(&format!(" ({})", stderr_text.trim()));
        }
        let _ = emit_event(
            &tx,
            ThreadStreamEvent::Error {
                bot_id: None,
                error: err,
            },
        )
        .await;
    }

    if let Ok(Some(updated)) = db.get_thread(&thread.id) {
        thread = updated;
    }
    let _ = emit_event(&tx, ThreadStreamEvent::StreamComplete { thread }).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateSkillReq, CreateThreadReq};
    use std::sync::Mutex as StdMutex;

    static ENV_LOCK: StdMutex<()> = StdMutex::new(());

    #[test]
    fn sync_thread_bots_to_skills_writes_only_skills_never_agents() {
        let db = Database::open_in_memory().expect("open in-memory db");
        let bots = db.list_bots().expect("list bots");
        let builder = bots
            .iter()
            .find(|b| b.id == "bot-builder")
            .expect("builder bot")
            .clone();

        // Add one enabled skill and one disabled skill
        let enabled_skill = db
            .create_skill(
                &builder.id,
                CreateSkillReq {
                    name: "Rust Safety".to_string(),
                    description: "Ensure zero unsafe blocks".to_string(),
                    instructions: "Run cargo clippy before finishing.".to_string(),
                },
            )
            .expect("create enabled skill");
        let disabled_skill = db
            .create_skill(
                &builder.id,
                CreateSkillReq {
                    name: "Deprecated Skill".to_string(),
                    description: "Should not appear".to_string(),
                    instructions: "Ignore me".to_string(),
                },
            )
            .expect("create disabled skill");
        db.update_skill(
            &disabled_skill.id,
            crate::models::UpdateSkillReq {
                name: None,
                description: None,
                instructions: None,
                enabled: Some(false),
            },
        )
        .expect("disable skill");

        let tmp = env::temp_dir().join(format!("clankers-skills-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).expect("create tmp dir");

        let synced = sync_thread_bots_to_skills(&tmp, &[builder.clone()], &db)
            .expect("sync skills");
        assert_eq!(synced.len(), 1);
        assert_eq!(synced[0].0, builder.id);
        assert_eq!(synced[0].1, "builder");

        let expected_path = tmp
            .join(".agents")
            .join("skills")
            .join("clankers-builder")
            .join("SKILL.md");
        assert_eq!(synced[0].2, expected_path);
        assert!(expected_path.is_file());

        // MUST NEVER create `.agents/agents/`
        assert!(!tmp.join(".agents").join("agents").exists());

        let content = fs::read_to_string(&expected_path).expect("read SKILL.md");
        assert!(content.contains("name: clankers-builder"));
        assert!(content.contains(&builder.system_prompt));
        assert!(content.contains(&enabled_skill.name));
        assert!(content.contains("Run cargo clippy before finishing."));
        assert!(!content.contains("Deprecated Skill"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn board_jsonl_parsing_and_seq_deduplication() {
        let raw = r#"
{"seq":1,"agent":"coordinator","text":"@builder build the widget"}
{"seq":2,"agent":"builder","text":"Widget built and tested."}
not-valid-json
{"seq":3,"agent":"qa-reviewer","text":"Verified edge cases."}
{"seq":4,"agent":"builder","text":"   "}
"#;
        let entries = parse_board_jsonl_content(raw);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].seq, 1);
        assert_eq!(entries[0].agent, "coordinator");
        assert_eq!(entries[1].seq, 2);
        assert_eq!(entries[1].agent, "builder");
        assert_eq!(entries[1].text, "Widget built and tested.");
        assert_eq!(entries[2].seq, 3);
        assert_eq!(entries[2].agent, "qa-reviewer");

        // Verify DB seq deduplication helper
        let db = Database::open_in_memory().expect("open db");
        let thread = db
            .create_thread(CreateThreadReq {
                title: "Swarm Dedup Test".to_string(),
                slug: None,
                topic: Some("Test dedup".to_string()),
                participant_ids: vec!["bot-builder".to_string()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: Some("acp_swarm".to_string()),
                acp_working_dir: None,
            })
            .expect("create thread");

        db.insert_thread_message(
            &thread.id,
            "bot",
            Some("bot-builder".to_string()),
            "Builder",
            Some("hexagon".to_string()),
            Some("#f9670e".to_string()),
            Some("antigravity".to_string()),
            "Widget built and tested.",
            None,
            vec![],
            vec![],
            Some(json!({ "swarm_board_seq": 2, "swarm_agent": "builder" })),
            true,
        )
        .expect("insert msg");

        let seqs = db
            .list_thread_swarm_board_seqs(&thread.id)
            .expect("list seqs");
        assert!(seqs.contains(&2));
        assert!(!seqs.contains(&3));
    }

    #[tokio::test]
    async fn e2e_mock_agy_turn1_permission_board_turn2_resume_and_cancel() {
        let _env_guard = ENV_LOCK.lock().expect("lock env");

        let tmp = env::temp_dir().join(format!("clankers-acp-e2e-{}", Uuid::new_v4()));
        let workspace_dir = tmp.join("workspace");
        let board_dir = tmp.join("board");
        fs::create_dir_all(&workspace_dir).expect("create workspace");
        fs::create_dir_all(&board_dir).expect("create board dir");

        let rpc_log_path = tmp.join("rpc_log.jsonl");
        let args_log_path = tmp.join("args_log.jsonl");
        let mock_agy_path = tmp.join("mock_agy.py");

        let python_script = format!(
            r####"#!/usr/bin/env python3
import json
import os
import sys

rpc_log = {rpc_log:?}
args_log = {args_log:?}
board_dir = {board_dir:?}

with open(args_log, "a") as f:
    f.write(json.dumps(sys.argv[1:]) + "\n")

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

session_id = "sess-mock-123"
resumed = False

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    with open(rpc_log, "a") as f:
        f.write(json.dumps(msg) + "\n")

    method = msg.get("method")
    msg_id = msg.get("id")

    if method == "initialize":
        send({{
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": {{
                "protocolVersion": 1,
                "agentInfo": {{"name": "mock-agy", "version": "0.1.0"}}
            }}
        }})
    elif method == "session/new":
        resumed = False
        send({{
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": {{"sessionId": session_id}}
        }})
    elif method == "session/resume":
        resumed = True
        req_sid = msg.get("params", {{}}).get("sessionId")
        send({{
            "jsonrpc": "2.0",
            "id": msg_id,
            "result": {{"sessionId": req_sid}}
        }})
    elif method == "session/prompt":
        prompt_text = msg["params"]["prompt"][0]["text"]
        if not resumed:
            # Write board.jsonl entries (one worker, one coordinator)
            bpath = os.path.join(board_dir, session_id, ".system_generated", "swarm")
            os.makedirs(bpath, exist_ok=True)
            with open(os.path.join(bpath, "board.jsonl"), "w") as bf:
                bf.write(json.dumps({{"seq": 1, "agent": "coordinator", "text": "internal brief"}}) + "\n")
                bf.write(json.dumps({{"seq": 2, "agent": "builder", "text": "Implemented the API endpoint."}}) + "\n")
                bf.write(json.dumps({{"seq": 3, "agent": "monitor", "text": "All workers active, checking in"}}) + "\n")
                bf.write(json.dumps({{"seq": 4, "agent": "qa-reviewer", "text": "@builder can you check line 42?"}}) + "\n")
                bf.write(json.dumps({{"seq": 5, "agent": "tech-lead", "text": "### Open Decisions\n- **Token TTL**: Choose 15m vs 1h expiry"}}) + "\n")
            with open(os.path.join(bpath, "members.json"), "w") as mf:
                json.dump({{
                    "title": "E2E Swarm",
                    "members": {{
                        "coordinator": {{"role": "coordinator", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": False}},
                        "builder-backend": {{"role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": False}},
                        "monitor": {{"role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": False}}
                    }}
                }}, mf)
            with open(os.path.join(bpath, "plan.json"), "w") as pf:
                json.dump({{"tasks": {{"builder-backend": "Implement API endpoints"}}}}, pf)

            # Request permission from client
            send({{
                "jsonrpc": "2.0",
                "id": 99,
                "method": "session/request_permission",
                "params": {{
                    "toolCall": {{"title": "Run cargo test", "kind": "execute"}},
                    "options": [
                        {{"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"}},
                        {{"optionId": "deny", "name": "Deny", "kind": "deny"}}
                    ]
                }}
            }})

            # Wait for permission reply
            perm_reply_raw = sys.stdin.readline()
            perm_reply = json.loads(perm_reply_raw)
            with open(rpc_log, "a") as f:
                f.write(json.dumps(perm_reply) + "\n")
            outcome = perm_reply["result"]["outcome"]

            send({{
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {{
                    "update": {{
                        "sessionUpdate": "agent_message_chunk",
                        "content": {{"type": "text", "text": f"Turn 1 complete (perm={{outcome.get('outcome')}}:{{outcome.get('optionId')}})"}}
                    }}
                }}
            }})
            send({{"jsonrpc": "2.0", "id": msg_id, "result": {{"stopReason": "end_turn"}}}})
        elif "CANCEL_ME" in prompt_text:
            send({{
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {{
                    "update": {{
                        "sessionUpdate": "agent_message_chunk",
                        "content": {{"type": "text", "text": "Working before cancel..."}}
                    }}
                }}
            }})
            # Wait for session/cancel notification
            for next_raw in sys.stdin:
                next_line = next_raw.strip()
                if not next_line:
                    continue
                next_msg = json.loads(next_line)
                with open(rpc_log, "a") as f:
                    f.write(json.dumps(next_msg) + "\n")
                if next_msg.get("method") == "session/cancel":
                    send({{"jsonrpc": "2.0", "id": msg_id, "result": {{"stopReason": "cancelled"}}}})
                    break
        else:
            send({{
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {{
                    "update": {{
                        "sessionUpdate": "agent_message_chunk",
                        "content": {{"type": "text", "text": f"Turn 2 resumed: {{prompt_text}}"}}
                    }}
                }}
            }})
            send({{"jsonrpc": "2.0", "id": msg_id, "result": {{"stopReason": "end_turn"}}}})
"####,
            rpc_log = rpc_log_path.to_string_lossy(),
            args_log = args_log_path.to_string_lossy(),
            board_dir = board_dir.to_string_lossy(),
        );

        fs::write(&mock_agy_path, python_script).expect("write mock_agy.py");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&mock_agy_path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&mock_agy_path, perms).unwrap();
        }

        env::set_var("CLANKERS_SWARM_BOARD_DIR", &board_dir);

        let db = Database::open_in_memory().expect("open db");
        let all_bots = db.list_bots().expect("list bots");
        let thread = db
            .create_thread(CreateThreadReq {
                title: "E2E ACP Swarm".to_string(),
                slug: None,
                topic: Some("Test ACP Swarm".to_string()),
                participant_ids: vec!["bot-builder".to_string()],
                team_ids: vec![],
                project_ids: vec![],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: Some("acp_swarm".to_string()),
                acp_working_dir: Some(workspace_dir.to_string_lossy().to_string()),
            })
            .expect("create thread");

        let mut settings = AppSettings::default();
        settings.antigravity_cli_path = mock_agy_path.to_string_lossy().to_string();

        let manager = AcpSwarmManager::new();

        // ---------------- TURN 1: session/new + permission + board.jsonl ----------------
        let (tx1, mut rx1) = mpsc::channel::<Result<Event, Infallible>>(64);
        let turn1_handle = tokio::spawn(handle_thread_turn(
            db.clone(),
            manager.clone(),
            thread.clone(),
            all_bots.clone(),
            settings.clone(),
            "Build the feature".to_string(),
            tx1,
        ));

        let mut saw_session_ready = false;
        let mut saw_working_bots_updated = false;
        let mut saw_permission_resolved = false;
        let mut saw_complete = false;

        while let Some(Ok(ev)) = rx1.recv().await {
            let ev_debug = format!("{ev:?}");
            // Extract JSON payload from Event debug or parse via helper:
            // Actually, let's check via manager pending_permissions when PermissionRequest arrives!
            if ev_debug.contains("acp_session_ready") {
                saw_session_ready = true;
            }
            if ev_debug.contains("working_bots_updated") {
                saw_working_bots_updated = true;
            }
            if ev_debug.contains("permission_request") {
                // Find the pending request_id in manager and resolve it
                let req_id = {
                    let guard = manager.pending_permissions.lock().unwrap();
                    guard.keys().next().cloned()
                };
                if let Some(rid) = req_id {
                    let ok = manager.resolve_permission(
                        &thread.id,
                        &rid,
                        "selected",
                        Some("allow_once"),
                    );
                    assert!(ok, "resolve_permission should return true");
                }
            }
            if ev_debug.contains("permission_resolved") {
                saw_permission_resolved = true;
            }
            if ev_debug.contains("stream_complete") {
                saw_complete = true;
            }
        }
        turn1_handle.await.expect("turn 1 join");

        assert!(saw_session_ready, "should emit AcpSessionReady");
        assert!(saw_working_bots_updated, "should emit WorkingBotsUpdated");
        assert!(saw_permission_resolved, "should emit PermissionResolved");
        assert!(saw_complete, "should emit StreamComplete");

        // Verify persisted session_id and messages (worker from board.jsonl + coordinator reply)
        let thread_after_t1 = db.get_thread(&thread.id).unwrap().unwrap();
        assert_eq!(
            thread_after_t1.acp_session_id.as_deref(),
            Some("sess-mock-123")
        );
        let msgs_t1 = db.list_thread_messages(&thread.id).unwrap();
        let builder_status = msgs_t1
            .iter()
            .find(|m| m.sender_name == "Builder" && m.content == "Implemented the API endpoint.")
            .expect("board.jsonl completion status update should be persisted");
        assert_eq!(
            builder_status
                .metadata
                .as_ref()
                .and_then(|v| v.get("kind"))
                .and_then(|v| v.as_str()),
            Some("status_update")
        );
        assert!(
            !msgs_t1.iter().any(|m| m.content == "internal brief"),
            "coordinator board.jsonl message should be skipped"
        );
        assert!(
            !msgs_t1.iter().any(|m| m.content.contains("checking in")),
            "monitor chatter should be dropped completely: {msgs_t1:?}"
        );
        assert!(
            !msgs_t1.iter().any(|m| m.content.contains("check line 42")),
            "bot-to-bot question chatter should be dropped completely: {msgs_t1:?}"
        );
        assert!(
            msgs_t1.iter().any(|m| {
                m.metadata
                    .as_ref()
                    .and_then(|v| v.get("kind"))
                    .and_then(|v| v.as_str())
                    == Some("decision_needed")
                    && m.content == "Token TTL"
            }),
            "worker decision should emit a decision_needed card: {msgs_t1:?}"
        );
        let decisions_t1 = db.list_thread_decisions(&thread.id, None).unwrap();
        assert!(
            decisions_t1.iter().any(|d| d.title == "Token TTL"),
            "worker decision should be persisted in thread_decisions: {decisions_t1:?}"
        );
        assert_eq!(
            db.get_thread_acp_board_last_seq(&thread.id).unwrap(),
            5,
            "acp_board_last_seq should advance past dropped and ingested entries"
        );
        assert!(
            msgs_t1
                .iter()
                .any(|m| m.content.contains("Turn 1 complete (perm=selected:allow_once)")),
            "coordinator reply should reflect resolved permission: {msgs_t1:?}"
        );

        // ---------------- TURN 2: session/resume with RAW user prompt ----------------
        let (tx2, mut rx2) = mpsc::channel::<Result<Event, Infallible>>(64);
        let turn2_handle = tokio::spawn(handle_thread_turn(
            db.clone(),
            manager.clone(),
            thread_after_t1.clone(),
            all_bots.clone(),
            settings.clone(),
            "Now add unit tests".to_string(),
            tx2,
        ));
        while rx2.recv().await.is_some() {}
        turn2_handle.await.expect("turn 2 join");

        // Verify board.jsonl seq=2 was NOT duplicated on Turn 2
        let msgs_t2 = db.list_thread_messages(&thread.id).unwrap();
        let builder_board_msgs: Vec<_> = msgs_t2
            .iter()
            .filter(|m| m.content == "Implemented the API endpoint.")
            .collect();
        assert_eq!(
            builder_board_msgs.len(),
            1,
            "board.jsonl message must not duplicate across turns"
        );
        assert!(
            msgs_t2
                .iter()
                .any(|m| m.content == "Turn 2 resumed: Now add unit tests"),
            "Turn 2 should pass raw prompt verbatim: {msgs_t2:?}"
        );

        // ---------------- TURN 3: cancel_thread -> session/cancel ----------------
        let (tx3, mut rx3) = mpsc::channel::<Result<Event, Infallible>>(64);
        let turn3_handle = tokio::spawn(handle_thread_turn(
            db.clone(),
            manager.clone(),
            thread_after_t1.clone(),
            all_bots.clone(),
            settings.clone(),
            "CANCEL_ME please".to_string(),
            tx3,
        ));

        let mut cancelled_sent = false;
        while let Some(Ok(ev)) = rx3.recv().await {
            let ev_debug = format!("{ev:?}");
            if !cancelled_sent && ev_debug.contains("Working before cancel") {
                assert!(manager.cancel_thread(&thread.id));
                cancelled_sent = true;
            }
        }
        turn3_handle.await.expect("turn 3 join");
        assert!(cancelled_sent, "should have triggered cancel_thread");

        // Verify CLI args never included `--agent`
        let args_log = fs::read_to_string(&args_log_path).expect("read args log");
        for line in args_log.lines() {
            let args: Vec<String> = serde_json::from_str(line).unwrap();
            assert_eq!(args, vec!["acp".to_string()], "must spawn unmodified `agy acp`");
        }

        // Verify RPC log: Turn 1 had /swarm + kill workers, Turn 2 had session/resume + raw prompt, Turn 3 had session/cancel
        let rpc_log = fs::read_to_string(&rpc_log_path).expect("read rpc log");
        let rpcs: Vec<Value> = rpc_log
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();

        let prompts: Vec<String> = rpcs
            .iter()
            .filter(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/prompt"))
            .filter_map(|v| {
                v.get("params")
                    .and_then(|p| p.get("prompt"))
                    .and_then(|arr| arr.get(0))
                    .and_then(|b| b.get("text"))
                    .and_then(|t| t.as_str())
                    .map(|s| s.to_string())
            })
            .collect();
        assert_eq!(prompts.len(), 3);
        assert!(prompts[0].starts_with("/swarm Build the feature"));
        assert!(prompts[0].contains("@builder"));
        assert!(prompts[0].contains(".agents/skills/clankers-builder/SKILL.md"));
        assert!(prompts[0].contains("kill all spawned workers"));
        assert_eq!(
            prompts[1], "Now add unit tests",
            "Turn 2 prompt must be raw user_content with zero persona wrapping or history replay"
        );

        let has_resume = rpcs
            .iter()
            .any(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/resume"));
        assert!(has_resume, "Turn 2 should call session/resume");

        let has_cancel = rpcs
            .iter()
            .any(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/cancel"));
        assert!(has_cancel, "Turn 3 should send session/cancel");

        env::remove_var("CLANKERS_SWARM_BOARD_DIR");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_thread_cwd_and_prompt_use_attached_projects() {
        let tmp = env::temp_dir().join(format!("clankers-acp-proj-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).expect("create project dir");

        let db = Database::open_in_memory().expect("open db");
        let proj = db
            .create_project(crate::models::CreateProjectReq {
                name: "Partful Web".into(),
                description: "Frontend repo".into(),
                path: Some(tmp.to_string_lossy().to_string()),
                color: "#1884fc".into(),
            })
            .expect("create project");

        let thread = db
            .create_thread(CreateThreadReq {
                title: "Partful Work".into(),
                slug: None,
                topic: Some("Ship landing page".into()),
                participant_ids: vec!["bot-builder".into()],
                team_ids: vec![],
                project_ids: vec![proj.id.clone()],
                created_by_bot_id: None,
                origin_message_id: None,
                initial_message: None,
                parent_thread_id: None,
                parent_message_id: None,
                execution_mode: Some("acp_swarm".into()),
                acp_working_dir: None,
            })
            .expect("create thread");

        let settings = AppSettings::default();
        let cwd = resolve_thread_cwd(&thread, &[], &settings);
        assert_eq!(cwd, tmp);

        let prompt = build_turn1_prompt("Build hero section", &[], &cwd, &thread.projects);
        assert!(prompt.contains("Thread Projects (Workspaces):"));
        assert!(prompt.contains("Partful Web (primary)"));
        assert!(prompt.contains(&tmp.to_string_lossy().to_string()));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_match_acp_available_model_and_bot_model_resolution() {
        let mut settings = AppSettings::default();
        settings.antigravity_model = "flash".into();

        let mut bot = Bot {
            id: "bot-1".into(),
            name: "Tech Lead".into(),
            shape: "flower".into(),
            color: "#1884fc".into(),
            description: String::new(),
            system_prompt: String::new(),
            is_private: true,
            pinned: false,
            section: None,
            hidden: false,
            unread_count: 0,
            voice: String::new(),
            voice_speed: String::new(),
            language: String::new(),
            computer_status: "asleep".into(),
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            role: "specialist".into(),
            provider: None,
            model: None,
            working_dir: None,
            antigravity_model: None,
        };

        // Tech Lead defaults to "pro" when antigravity_model is unset; Builder defaults to "flash";
        // general specialists inherit settings.antigravity_model; explicit overrides always win.
        assert_eq!(resolve_antigravity_model_for_bot(&bot, &settings), "pro");
        bot.antigravity_model = Some("gemini-4-neon-high".into());
        assert_eq!(
            resolve_antigravity_model_for_bot(&bot, &settings),
            "gemini-4-neon-high"
        );

        let mut builder_bot = bot.clone();
        builder_bot.id = "bot-builder".into();
        builder_bot.name = "Builder".into();
        builder_bot.antigravity_model = None;
        settings.antigravity_model = "pro".into();
        assert_eq!(resolve_antigravity_model_for_bot(&builder_bot, &settings), "flash");
        builder_bot.antigravity_model = Some("gemini-4-neon-high".into());
        assert_eq!(
            resolve_antigravity_model_for_bot(&builder_bot, &settings),
            "gemini-4-neon-high"
        );

        let mut specialist = bot.clone();
        specialist.id = "bot-qa".into();
        specialist.name = "QA Reviewer".into();
        specialist.antigravity_model = None;
        settings.antigravity_model = "flash".into();
        assert_eq!(resolve_antigravity_model_for_bot(&specialist, &settings), "flash");

        let session_resp = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "sessionId": "sess_1",
                "models": {
                    "currentModelId": "gemini-4-flash",
                    "availableModels": [
                        { "modelId": "gemini-4-flash", "name": "Gemini 4 Flash" },
                        { "modelId": "gemini-4-neon-high", "name": "Gemini 4 Neon (High)" }
                    ]
                }
            }
        });

        // Already current -> None (no redundant set_model)
        assert_eq!(match_acp_available_model(&session_resp, "flash"), None);
        // Substring / exact match to non-current model -> Some(modelId)
        assert_eq!(
            match_acp_available_model(&session_resp, "neon").as_deref(),
            Some("gemini-4-neon-high")
        );
        assert_eq!(
            match_acp_available_model(&session_resp, "Gemini 4 Neon (High)").as_deref(),
            Some("gemini-4-neon-high")
        );
    }

    #[tokio::test]
    async fn test_acp_swarm_sends_set_model_when_available_models_match() {
        let tmp = env::temp_dir().join(format!("clankers-acp-setmodel-{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).expect("create tmp");
        let mock_agy_path = tmp.join("mock_agy_model.py");
        let rpc_log_path = tmp.join("rpc.log");

        let script = format!(
            r#"#!/usr/bin/env python3
import sys, json

rpc_log = {rpc_log:?}
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    with open(rpc_log, "a") as f:
        f.write(json.dumps(msg) + "\n")
    m = msg.get("method")
    mid = msg.get("id")
    if m == "initialize":
        send({{"jsonrpc":"2.0","id":mid,"result":{{"protocolVersion":1}}}})
    elif m == "session/new":
        send({{"jsonrpc":"2.0","id":mid,"result":{{"sessionId":"sess_m1","models":{{"currentModelId":"gemini-4-flash","availableModels":[{{"modelId":"gemini-4-flash","name":"Gemini 4 Flash"}},{{"modelId":"gemini-4-neon-high","name":"Gemini 4 Neon (High)"}}]}}}}}})
    elif m == "session/set_model":
        send({{"jsonrpc":"2.0","id":mid,"result":{{}}}})
    elif m == "session/prompt":
        send({{"jsonrpc":"2.0","method":"session/update","params":{{"update":{{"sessionUpdate":"agent_message_chunk","content":{{"type":"text","text":"Done with neon"}}}}}}}})
        send({{"jsonrpc":"2.0","id":mid,"result":{{"stopReason":"end_turn"}}}})
"#,
            rpc_log = rpc_log_path.to_string_lossy().to_string()
        );
        fs::write(&mock_agy_path, script).expect("write script");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&mock_agy_path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&mock_agy_path, perms).unwrap();
        }

        let db = Database::open_in_memory().expect("db");
        let thread = db
            .create_thread(crate::models::CreateThreadReq {
                title: "Model Test".into(),
                slug: None,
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
                acp_working_dir: Some(tmp.to_string_lossy().to_string()),
            })
            .expect("thread");

        let all_bots = db.list_bots().expect("bots");
        let mut settings = AppSettings::default();
        settings.antigravity_model = "gemini-4-neon-high".into();
        settings.antigravity_cli_path = mock_agy_path.to_string_lossy().to_string();

        let mgr = AcpSwarmManager::new();
        let (tx, mut rx) = mpsc::channel(64);
        handle_thread_turn(
            db.clone(),
            mgr,
            thread,
            all_bots,
            settings,
            "Test model selection".into(),
            tx,
        )
        .await;
        while rx.recv().await.is_some() {}

        let log_raw = fs::read_to_string(&rpc_log_path).expect("read rpc log");
        let set_model_entry = log_raw
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v.get("method").and_then(|m| m.as_str()) == Some("session/set_model"));
        assert!(
            set_model_entry.is_some(),
            "expected session/set_model RPC in log: {log_raw}"
        );
        assert_eq!(
            set_model_entry.unwrap()["params"]["modelId"],
            "gemini-4-neon-high"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_swarm_working_bots_maps_active_shards_and_excludes_killed_idle_monitor() {
        let db = Database::open_in_memory().expect("open db");
        let bots = db.list_bots().expect("list bots");

        let members_json = r#"{
            "title": "Viewer Build",
            "members": {
                "coordinator": { "role": "coordinator", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false },
                "monitor": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false },
                "builder-backend": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false },
                "builder-frontend": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false },
                "tech-lead": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false },
                "research": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "mentions", "killed": false },
                "qa-reviewer": { "role": "worker", "phase": "KILLED", "desired_state": "KILLED", "wake_mode": "working", "killed": true }
            }
        }"#;
        let plan_json = r#"{
            "tasks": {
                "builder-backend": "Implement Rust artifact APIs",
                "builder-frontend": "Build Svelte ViewerPane",
                "tech-lead": "Review architecture and verify"
            }
        }"#;

        let working = parse_swarm_working_bots(members_json, Some(plan_json), &bots);
        assert_eq!(working.len(), 3, "expected 3 active workers: {working:?}");

        assert_eq!(working[0].id, "swarm:builder-backend");
        assert_eq!(working[0].bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(working[0].name, "Builder (backend)");
        assert_eq!(
            working[0].activity.as_deref(),
            Some("Implement Rust artifact APIs")
        );

        assert_eq!(working[1].id, "swarm:builder-frontend");
        assert_eq!(working[1].bot_id.as_deref(), Some("bot-builder"));
        assert_eq!(working[1].name, "Builder (frontend)");
        assert_eq!(
            working[1].activity.as_deref(),
            Some("Build Svelte ViewerPane")
        );

        assert_eq!(working[2].id, "swarm:tech-lead");
        assert_eq!(working[2].bot_id.as_deref(), Some("bot-tech-lead"));
        assert_eq!(working[2].name, "Tech Lead");
        assert_eq!(
            working[2].activity.as_deref(),
            Some("Review architecture and verify")
        );

        // When no non-coordinator workers are actively working, fall back to Antigravity Coordinator
        let idle_members_json = r#"{
            "members": {
                "coordinator": { "role": "coordinator", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false },
                "builder": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "mentions", "killed": false },
                "monitor": { "role": "worker", "phase": "RUNNING", "desired_state": "RUNNING", "wake_mode": "working", "killed": false }
            }
        }"#;
        let fallback = parse_swarm_working_bots(idle_members_json, None, &bots);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].id, COORDINATOR_BOT_ID);
        assert_eq!(fallback[0].name, COORDINATOR_BOT_NAME);
    }

    #[test]
    fn test_turn1_prompt_includes_plan_execute_protocol_for_tech_lead_and_builder() {
        let db = Database::open_in_memory().expect("open db");
        let bots = db.list_bots().expect("list bots");
        let settings = AppSettings::default();
        let cwd = env::temp_dir();

        let tl = bots.iter().find(|b| b.id == "bot-tech-lead").expect("tech lead").clone();
        let builder = bots.iter().find(|b| b.id == "bot-builder").expect("builder").clone();

        let synced_both = vec![
            (tl.id.clone(), "tech-lead".to_string(), cwd.join(".agents/skills/clankers-tech-lead/SKILL.md")),
            (builder.id.clone(), "builder".to_string(), cwd.join(".agents/skills/clankers-builder/SKILL.md")),
        ];
        let mut bot_models = HashMap::new();
        bot_models.insert(tl.id.clone(), resolve_antigravity_model_for_bot(&tl, &settings));
        bot_models.insert(builder.id.clone(), resolve_antigravity_model_for_bot(&builder, &settings));

        let with_pair = build_turn1_prompt_with_context(
            "Ship feature X",
            &synced_both,
            &cwd,
            &[],
            &[tl.clone(), builder.clone()],
            &bot_models,
            None,
        );
        assert!(with_pair.contains("Plan-Execute Orchestration Protocol"));
        assert!(with_pair.contains("@tech-lead"));
        assert!(with_pair.contains("`pro`"));
        assert!(with_pair.contains("@builder"));
        assert!(with_pair.contains("`flash`"));

        let synced_only_tl = vec![synced_both[0].clone()];
        let without_pair = build_turn1_prompt_with_context(
            "Review architecture",
            &synced_only_tl,
            &cwd,
            &[],
            &[tl],
            &bot_models,
            None,
        );
        assert!(!without_pair.contains("Plan-Execute Orchestration Protocol"));
    }
}
