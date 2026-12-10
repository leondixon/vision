use crate::artifacts;
use crate::db::Database;
use crate::integrations;
use crate::models::{
    AppSettings, Artifact, Bot, CardOption, InteractiveCard, Message, Skill, Thread, ThreadMessage,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub fn build_onboarding_greeting(bot: &Bot, user_name: &str) -> (String, InteractiveCard) {
    let first_name = user_name.split_whitespace().next().unwrap_or("there");
    let desc = bot.description.trim();
    let prompt_lower = format!("{} {}", desc, bot.system_prompt).to_lowercase();

    let greeting = if !desc.is_empty() {
        format!(
            "Hi {}, I'm {}. {} Let's figure out how I can be most useful to you first.",
            first_name, bot.name, desc
        )
    } else {
        format!(
            "Hi {}, I'm {}. Glad to be here! Let's work out how I can be most useful to you.",
            first_name, bot.name
        )
    };

    let options = if prompt_lower.contains("code")
        || prompt_lower.contains("engineer")
        || prompt_lower.contains("qa")
        || prompt_lower.contains("debug")
        || prompt_lower.contains("review")
    {
        vec![
            CardOption {
                letter: "A".into(),
                label: "Review code, diffs, or architecture".into(),
                is_other: false,
            },
            CardOption {
                letter: "B".into(),
                label: "Debug a bug or failing test".into(),
                is_other: false,
            },
            CardOption {
                letter: "C".into(),
                label: "Set up an automated QA or monitoring routine".into(),
                is_other: false,
            },
            CardOption {
                letter: "D".into(),
                label: "Something else".into(),
                is_other: true,
            },
        ]
    } else if prompt_lower.contains("research")
        || prompt_lower.contains("analy")
        || prompt_lower.contains("benchmark")
        || prompt_lower.contains("write")
    {
        vec![
            CardOption {
                letter: "A".into(),
                label: "Run a deep dive or competitive comparison".into(),
                is_other: false,
            },
            CardOption {
                letter: "B".into(),
                label: "Summarize documents, links, or notes".into(),
                is_other: false,
            },
            CardOption {
                letter: "C".into(),
                label: "Draft a brief or structured memo".into(),
                is_other: false,
            },
            CardOption {
                letter: "D".into(),
                label: "Something else".into(),
                is_other: true,
            },
        ]
    } else {
        vec![
            CardOption {
                letter: "A".into(),
                label: "Testing out new ideas or workflows".into(),
                is_other: false,
            },
            CardOption {
                letter: "B".into(),
                label: "Code reviews, QA, and engineering tasks".into(),
                is_other: false,
            },
            CardOption {
                letter: "C".into(),
                label: "Keeping on top of messages and daily routines".into(),
                is_other: false,
            },
            CardOption {
                letter: "D".into(),
                label: "Research and general questions".into(),
                is_other: false,
            },
            CardOption {
                letter: "E".into(),
                label: "Something else".into(),
                is_other: true,
            },
        ]
    };

    let card = InteractiveCard {
        question: format!("What would you like {} to help with first?", bot.name),
        options,
        answered_index: None,
        dismissed: false,
    };
    (greeting, card)
}

pub const CHAT_HARNESS_BOT_ID: &str = "harness-assistant";

pub fn is_chat_harness_bot(bot: &Bot) -> bool {
    bot.id == CHAT_HARNESS_BOT_ID
}

/// Neutral plain-LLM responder used for all chat threads, completely decoupled from
/// workspace job-runner Bots.
pub fn default_chat_harness_bot() -> Bot {
    Bot {
        id: CHAT_HARNESS_BOT_ID.to_string(),
        name: "Assistant".to_string(),
        shape: "spark".to_string(),
        color: "#5e6ad2".to_string(),
        description: "Direct plain-LLM coding and product assistant powered by Linear and repository context.".to_string(),
        system_prompt: "You are Clankers Assistant, a direct, self-directed engineering and product LLM. Use the attached Linear ticket and repository context to answer questions, grill ambiguous choices when asked, break implementation work into WorkflowTasks, make clean atomic git commits, and spawn your own internal subagents or parallel tool calls whenever helpful. Never invent persona-bot identities or @mention workspace bots for handoffs.".to_string(),
        is_private: false,
        pinned: false,
        section: None,
        hidden: true,
        unread_count: 0,
        voice: String::new(),
        voice_speed: String::new(),
        language: "Auto-detect".to_string(),
        computer_status: "awake".to_string(),
        last_message_preview: String::new(),
        last_message_at: String::new(),
        created_at: String::new(),
        updated_at: String::new(),
        role: "assistant".to_string(),
        provider: None,
        model: None,
        working_dir: None,
        code_dir: None,
        antigravity_model: None,
        computer_target: "local".to_string(),
    }
}

pub fn is_tech_lead_bot(bot: &Bot) -> bool {
    bot.id == "bot-tech-lead"
        || bot.id == "bot-antigravity"
        || bot.name.trim().eq_ignore_ascii_case("tech lead")
}

pub fn is_builder_bot(bot: &Bot) -> bool {
    bot.id == "bot-builder"
        || bot.id == "bot-claude-code"
        || bot.name.trim().eq_ignore_ascii_case("builder")
}

pub fn is_claude_code_bot(bot: &Bot) -> bool {
    bot.provider
        .as_deref()
        .map(str::trim)
        .is_some_and(|p| p.eq_ignore_ascii_case("claude_code"))
}

// `bot.model` predates per-provider fields and may hold stale non-Claude IDs from older runtimes.
fn is_claude_model_id(model: &str) -> bool {
    let m = model.trim().to_ascii_lowercase();
    ["sonnet", "opus", "haiku"]
        .iter()
        .any(|alias| m == *alias || m.starts_with(&format!("{alias}[")))
        || m.starts_with("claude-")
}

pub fn resolve_effective_provider_model(bot: &Bot, settings: &AppSettings) -> (String, String) {
    if is_claude_code_bot(bot) {
        let model = bot
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| is_claude_model_id(m))
            .unwrap_or_else(|| settings.claude_model.trim())
            .to_string();
        return ("claude_code".to_string(), model);
    }

    let model = bot
        .antigravity_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let am = settings.antigravity_model.trim();
            if !am.is_empty() {
                Some(am)
            } else {
                None
            }
        })
        .or_else(|| {
            bot.model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| {
            if is_tech_lead_bot(bot) || is_builder_bot(bot) || is_chat_harness_bot(bot) {
                "neon"
            } else {
                ""
            }
        })
        .to_string();

    ("antigravity".to_string(), model)
}

pub fn resolve_swarm_model_for_task(
    difficulty: &str,
    risk: &str,
    explicit_override: Option<&str>,
    settings: &AppSettings,
) -> String {
    if let Some(ov) = explicit_override.map(str::trim).filter(|s| !s.is_empty()) {
        return ov.to_string();
    }
    if difficulty.eq_ignore_ascii_case("simple") && risk.eq_ignore_ascii_case("low") {
        return "hydrogen".to_string();
    }
    let configured = settings.antigravity_model.trim();
    if configured.is_empty()
        || configured.eq_ignore_ascii_case("pro")
        || configured.eq_ignore_ascii_case("flash")
        || configured.eq_ignore_ascii_case("flash_lite")
    {
        "neon".to_string()
    } else {
        configured.to_string()
    }
}

pub fn build_workspace_context(
    bot: &Bot,
    connected_apps: &[String],
    vault_labels: &[String],
) -> Option<String> {
    let mut lines = Vec::new();
    lines.push(format!("Bot computer status: {}", bot.computer_status));
    if !connected_apps.is_empty() {
        lines.push(format!("Connected apps: {}", connected_apps.join(", ")));
    }
    if !vault_labels.is_empty() {
        lines.push(format!(
            "Saved Vault entries (labels only; passwords are never exposed): {}",
            vault_labels.join(", ")
        ));
    }
    if lines.is_empty() {
        None
    } else {
        Some(format!("Workspace context:\n{}", lines.join("\n")))
    }
}

const MAX_SKILL_INSTRUCTION_CHARS: usize = 600;

const USER_FACING_SUMMARY_RULE: &str = "Summarize only what functionality was added, changed, or fixed in 2–5 concise plain-language bullets (briefly note if verified). Omit file paths, `file://` links, commit SHAs, symbol names, diff stats, raw code blocks, and test logs (Guide covers file-level technicals).";

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push('…');
    out
}

pub(crate) fn resolve_system_prompt(
    bot: &Bot,
    skills: &[Skill],
    settings: &AppSettings,
    extra_context: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    let first_name = settings
        .user_name
        .split_whitespace()
        .next()
        .unwrap_or("the user");
    parts.push(format!(
        "You are {}, a concise, helpful desktop AI Bot chatting with {}.",
        bot.name, first_name
    ));
    if !bot.description.trim().is_empty() {
        parts.push(format!("Purpose: {}", bot.description.trim()));
    }
    if !bot.system_prompt.trim().is_empty() {
        parts.push(bot.system_prompt.trim().to_string());
    }
    let lang = bot.language.trim();
    if !lang.is_empty()
        && !lang.eq_ignore_ascii_case("auto-detect")
        && !lang.eq_ignore_ascii_case("english")
        && !lang.eq_ignore_ascii_case("follow system")
    {
        parts.push(format!("Always respond in {}.", lang));
    }
    if let Some(code_dir) = bot
        .code_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(format!(
            "Bot Code Workspace: `{code_dir}` (store reusable scripts in `scripts/` and persistent state in `data/` so recurring jobs and webhooks can reuse your code)."
        ));
    }
    if let Some(extra) = extra_context {
        if !extra.trim().is_empty() {
            parts.push(extra.trim().to_string());
        }
    }
    let active_skills: Vec<String> = skills
        .iter()
        .filter(|s| s.enabled)
        .map(|s| {
            let name = s.name.trim();
            let desc = s.description.trim();
            let instr = truncate_chars(&s.instructions, MAX_SKILL_INSTRUCTION_CHARS);
            match (desc.is_empty(), instr.is_empty()) {
                (true, true) => format!("- {}", name),
                (false, true) => format!("- {}: {}", name, desc),
                (true, false) => format!("- {}: {}", name, instr),
                (false, false) => format!("- {}: {} ({})", name, desc, instr),
            }
        })
        .collect();
    if !active_skills.is_empty() {
        parts.push(format!("Active skills:\n{}", active_skills.join("\n")));
    }
    parts.push(artifacts::ARTIFACT_PROMPT_HINT.to_string());
    parts.join("\n\n")
}

fn resolve_thread_system_prompt(
    bot: &Bot,
    thread: &Thread,
    skills: &[Skill],
    settings: &AppSettings,
    workspace_context: Option<&str>,
) -> String {
    let participant_list: Vec<String> = thread
        .participants
        .iter()
        .map(|p| {
            if p.is_lead {
                format!("{} (lead)", p.name)
            } else {
                p.name.clone()
            }
        })
        .collect();

    let is_main_thread = thread.parent_thread_id.is_none() && thread.decision_id.is_none();
    let is_direct_harness = is_chat_harness_bot(bot) || thread.participants.len() <= 1;
    let guidance = if is_main_thread {
        if is_direct_harness {
            format!(
                "You are working directly in this chat with the attached Linear ticket and repository context. Break multi-step implementation into `WorkflowTask`s, make clean atomic commits, and spawn your own internal subagents or parallel tool calls whenever helpful (do NOT @mention workspace bots). Keep status updates concise, list user choices under `### Open Decisions` as `- **Title**: context/options`, and when finished conclude cleanly: {}",
                USER_FACING_SUMMARY_RULE
            )
        } else {
            "The user sees only concise status updates and decisions here. Keep updates to 1–3 sentences, and list user choices under `### Open Decisions` as `- **Title**: context/options`.".to_string()
        }
    } else if thread.decision_id.is_some() {
        "Decision side thread: keep discussion concise here and do NOT emit `implementation-outcome` blocks. Once the user confirms a choice, end with a fenced `decision-resolution` block (1–2 sentence summary of the chosen outcome) so Clankers resolves it and posts only that outcome to the main thread.".to_string()
    } else {
        format!(
            "Sub-chat: stay concise. When an implementation is completed, conclude with a plain-language summary (optionally in a fenced `implementation-outcome` block) to post to the main thread. {}",
            USER_FACING_SUMMARY_RULE
        )
    };

    let mut extra = if is_direct_harness {
        format!(
            "Thread: #{} ({}).\n\
             Topic: {}\n\
             {}",
            thread.slug,
            thread.title,
            if thread.topic.trim().is_empty() {
                "General collaboration"
            } else {
                thread.topic.trim()
            },
            guidance
        )
    } else {
        format!(
            "Thread: #{} ({}).\n\
             Topic: {}\n\
             Participants: {}\n\
             {}",
            thread.slug,
            thread.title,
            if thread.topic.trim().is_empty() {
                "General collaboration"
            } else {
                thread.topic.trim()
            },
            participant_list.join(", "),
            guidance
        )
    };
    if let Some(br) = thread
        .worktree_branch
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        extra.push_str(&format!(
            "\n\nWorktree isolation: commit only on branch `{br}`; never switch branches or edit the base checkout."
        ));
    }
    if let Some(ws) = workspace_context {
        if !ws.trim().is_empty() {
            extra.push_str("\n\n");
            extra.push_str(ws.trim());
        }
    }
    resolve_system_prompt(bot, skills, settings, Some(&extra))
}

#[derive(Debug, Clone)]
struct LlmTurn {
    id: String,
    role: String,
    text: String,
}

fn is_oneshot_helper_bot(bot: &Bot) -> bool {
    matches!(bot.id.as_str(), "bot-summarizer" | "bot-pr-explainer")
}

fn build_reply_prefix(reply_to_id: Option<&str>, lookup: &HashMap<&str, &str>) -> String {
    let Some(rid) = reply_to_id else {
        return String::new();
    };
    let Some(quoted) = lookup.get(rid) else {
        return String::new();
    };
    let snippet: String = quoted
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect();
    if snippet.is_empty() {
        String::new()
    } else {
        format!("[Replying to: \"{}\"]\n", snippet)
    }
}

pub const MAX_HISTORY_MESSAGE_CHARS: usize = 6_000;

pub fn truncate_middle_chars(text: &str, max_chars: usize) -> String {
    let total_chars = text.chars().count();
    if total_chars <= max_chars {
        return text.to_string();
    }
    let head_chars = (max_chars * 60) / 100;
    let tail_chars = max_chars.saturating_sub(head_chars);
    let omitted = total_chars.saturating_sub(head_chars + tail_chars);

    let head = if head_chars == 0 {
        ""
    } else {
        text.char_indices()
            .nth(head_chars)
            .map(|(idx, _)| &text[..idx])
            .unwrap_or(text)
    };
    let tail = if tail_chars == 0 {
        ""
    } else {
        let tail_start_char = total_chars - tail_chars;
        text.char_indices()
            .nth(tail_start_char)
            .map(|(idx, _)| &text[idx..])
            .unwrap_or("")
    };

    format!("{head}\n... [{omitted} chars omitted] ...\n{tail}")
}

pub fn estimate_active_tokens(
    system_prompt: &str,
    turns: &[integrations::AcpHistoryTurn],
) -> usize {
    let total_bytes =
        system_prompt.len() + turns.iter().map(|t| t.formatted.len()).sum::<usize>();
    total_bytes / 4
}

fn build_dm_turns(history: &[Message]) -> Vec<LlmTurn> {
    let lookup: HashMap<&str, &str> = history
        .iter()
        .map(|m| (m.id.as_str(), m.content.as_str()))
        .collect();

    let window: Vec<&Message> = history
        .iter()
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
        .collect();
    let last_idx = window.len().saturating_sub(1);

    window
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let prefix = build_reply_prefix(m.reply_to_id.as_deref(), &lookup);
            let raw_text = if m.content.trim().is_empty() && !m.attachments.is_empty() {
                let names: Vec<&str> = m
                    .attachments
                    .iter()
                    .map(|a| a.original_name.as_str())
                    .collect();
                format!("{}[Attached: {}]", prefix, names.join(", "))
            } else {
                format!("{}{}", prefix, m.content)
            };
            let text = if idx < last_idx {
                truncate_middle_chars(&raw_text, MAX_HISTORY_MESSAGE_CHARS)
            } else {
                raw_text
            };
            LlmTurn {
                id: m.id.clone(),
                role: m.role.clone(),
                text,
            }
        })
        .collect()
}

fn format_dm_prompt_from_turns(turns: &[LlmTurn]) -> String {
    if turns.len() == 1 {
        return turns[0].text.clone();
    }
    let mut lines = Vec::new();
    for t in turns {
        let who = if t.role == "user" { "User" } else { "Assistant" };
        lines.push(format!("{}: {}", who, t.text.trim()));
    }
    lines.join("\n\n")
}

fn build_dm_history_turns(turns: &[LlmTurn]) -> Vec<integrations::AcpHistoryTurn> {
    turns
        .iter()
        .map(|t| {
            let is_self_assistant = t.role != "user";
            let formatted = if is_self_assistant {
                format!("Assistant: {}", t.text.trim())
            } else {
                t.text.trim().to_string()
            };
            integrations::AcpHistoryTurn {
                id: t.id.clone(),
                formatted,
                is_self_assistant,
            }
        })
        .collect()
}

fn build_thread_history_turns(
    history: &[ThreadMessage],
    bot_id: &str,
) -> Vec<integrations::AcpHistoryTurn> {
    let window: Vec<&ThreadMessage> = history
        .iter()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
        .collect();
    let last_idx = window.len().saturating_sub(1);

    window
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let raw_body = if m.content.trim().is_empty() {
                let names: Vec<&str> = m
                    .attachments
                    .iter()
                    .map(|a| a.original_name.as_str())
                    .collect();
                format!("[Attached: {}]", names.join(", "))
            } else {
                m.content.trim().to_string()
            };
            let body = if idx < last_idx {
                truncate_middle_chars(&raw_body, MAX_HISTORY_MESSAGE_CHARS)
            } else {
                raw_body
            };
            integrations::AcpHistoryTurn {
                id: m.id.clone(),
                formatted: format!("[{}]: {}", m.sender_name, body),
                is_self_assistant: m.sender_bot_id.as_deref() == Some(bot_id),
            }
        })
        .collect()
}

fn format_thread_prompt_from_turns(
    thread: &Thread,
    turns: &[integrations::AcpHistoryTurn],
    bot_name: &str,
    volatile_context: Option<&str>,
) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Thread: #{} — {}", thread.slug, thread.title));
    if !thread.topic.trim().is_empty() {
        lines.push(format!("Topic: {}", thread.topic.trim()));
    }
    lines.push("Recent messages:".to_string());
    for t in turns {
        lines.push(t.formatted.clone());
    }
    if let Some(vc) = volatile_context.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(vc.to_string());
    }
    lines.push(format!("Respond now as {}.", bot_name));
    lines.join("\n\n")
}

fn build_thread_delta_suffix(bot_name: &str, volatile_context: Option<&str>) -> String {
    match volatile_context.map(str::trim).filter(|s| !s.is_empty()) {
        Some(vc) => format!("{vc}\n\nRespond now as {bot_name}."),
        None => format!("Respond now as {bot_name}."),
    }
}

// ============================================================================
// Artifact Tool Hook (retained for route call-site compatibility)
// ============================================================================

#[derive(Clone)]
pub struct ArtifactToolHook {
    #[allow(dead_code)]
    pub scope_type: String,
    #[allow(dead_code)]
    pub scope_id: Option<String>,
    #[allow(dead_code)]
    pub artifact_tx: Option<mpsc::Sender<(Artifact, bool)>>,
    pub created_artifact_ids: Arc<Mutex<Vec<String>>>,
}

impl ArtifactToolHook {
    pub fn new(
        scope_type: impl Into<String>,
        scope_id: Option<String>,
        artifact_tx: Option<mpsc::Sender<(Artifact, bool)>>,
    ) -> Self {
        Self {
            scope_type: scope_type.into(),
            scope_id,
            artifact_tx,
            created_artifact_ids: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn take_created_ids(&self) -> Vec<String> {
        self.created_artifact_ids
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default()
    }
}

// ============================================================================
// Public Streaming Entrypoints (Antigravity ACP, Claude Code CLI)
// ============================================================================

const MAX_PROMPT_LESSONS: usize = 12;

pub(crate) fn append_active_lessons_for_bot(
    sys: &mut String,
    bot_id: &str,
    db: Option<&Database>,
) {
    append_active_lessons_for_context(sys, bot_id, &[], db);
}

pub(crate) fn append_active_lessons_for_context(
    sys: &mut String,
    bot_id: &str,
    project_ids: &[String],
    db: Option<&Database>,
) {
    let Some(database) = db else {
        return;
    };
    let Ok(lessons) = database.list_active_lessons_for_context(bot_id, project_ids) else {
        return;
    };
    if let Some(block) = crate::feedback::format_lessons_for_system_prompt(&lessons, MAX_PROMPT_LESSONS) {
        if !sys.is_empty() {
            sys.push_str("\n\n");
        }
        sys.push_str(&block);
        let applied_ids: Vec<String> = lessons
            .iter()
            .filter(|l| l.enabled && !l.lesson.trim().is_empty())
            .take(MAX_PROMPT_LESSONS)
            .map(|l| l.id.clone())
            .collect();
        let _ = database.increment_lessons_applied(&applied_ids);
    }
}

pub fn resolve_model_with_override(
    bot: &Bot,
    settings: &AppSettings,
    workflow: Option<&crate::models::ThreadWorkflow>,
    model_override: Option<&str>,
) -> (String, String) {
    if let Some(ov) = model_override.map(str::trim).filter(|s| !s.is_empty()) {
        if is_claude_model_id(ov) {
            return ("claude_code".to_string(), ov.to_string());
        }
        return ("antigravity".to_string(), ov.to_string());
    }
    let (provider, mut model) = resolve_effective_provider_model(bot, settings);
    if provider != "claude_code" {
        if let Some(wf) = workflow {
            let bot_custom = bot
                .antigravity_model
                .as_deref()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && !s.eq_ignore_ascii_case("neon")
                        && !s.eq_ignore_ascii_case("pro")
                        && !s.eq_ignore_ascii_case("flash")
                });
            model = resolve_swarm_model_for_task(
                &wf.difficulty,
                &wf.risk,
                bot_custom,
                settings,
            );
        }
    }
    (provider, model)
}

#[allow(clippy::too_many_arguments)]
pub fn stream_reply_with_context(
    mut bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
    extra_system_context: Option<String>,
    _workspace_bots: Vec<Bot>,
    db: Option<Database>,
    _artifact_hook: Option<ArtifactToolHook>,
    model_override: Option<String>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        if !is_oneshot_helper_bot(&bot) && !is_chat_harness_bot(&bot) {
            if let Some(ref d) = db {
                if let Ok(cd) = crate::bot_code::ensure_bot_code_dir(d, &bot) {
                    bot.code_dir = Some(cd.to_string_lossy().to_string());
                }
            }
        }
        let (provider, model) =
            resolve_model_with_override(&bot, &settings, None, model_override.as_deref());
        let mut sys = resolve_system_prompt(&bot, &skills, &settings, extra_system_context.as_deref());
        append_active_lessons_for_bot(&mut sys, &bot.id, db.as_ref());
        let turns = build_dm_turns(&history);
        let prompt = format_dm_prompt_from_turns(&turns);

        let model_opt = (!model.trim().is_empty()).then_some(model.as_str());
        let valid_code_dir = bot
            .code_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(str::to_string);
        let effective_working_dir: Option<String> = bot
            .working_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(str::to_string)
            .or_else(|| valid_code_dir.clone());
        let mut extra_dirs: Vec<String> = Vec::new();
        if let Some(ref cd) = valid_code_dir {
            if effective_working_dir.as_deref() != Some(cd.as_str()) {
                extra_dirs.push(cd.clone());
            }
        }

        if provider == "claude_code" {
            let claude_session_req = if is_oneshot_helper_bot(&bot) {
                None
            } else {
                Some(integrations::ClaudeSessionRequest {
                    scope: format!("dm:{}", bot.id),
                    history_turns: build_dm_history_turns(&turns),
                    delta_suffix: None,
                })
            };
            let result = integrations::stream_claude_code_with_session(
                &sys,
                &prompt,
                model_opt,
                effective_working_dir.as_deref(),
                &extra_dirs,
                &settings,
                claude_session_req.as_ref(),
                &tx,
            )
            .await;
            if let Err(err) = result {
                let _ = tx.send(Err(err)).await;
            }
            return;
        }

        let session_req = if is_oneshot_helper_bot(&bot) {
            None
        } else {
            let key = integrations::build_acp_session_key(
                format!("dm:{}", bot.id),
                model_opt,
                &sys,
                effective_working_dir.as_deref(),
                &settings,
            );
            Some(integrations::AcpSessionRequest {
                key,
                history_turns: build_dm_history_turns(&turns),
                delta_suffix: None,
            })
        };

        let result = integrations::stream_antigravity_acp_with_session(
            &sys,
            &prompt,
            model_opt,
            effective_working_dir.as_deref(),
            &extra_dirs,
            &settings,
            session_req.as_ref(),
            &tx,
        )
        .await;

        if let Err(err) = result {
            let _ = tx.send(Err(err)).await;
        }
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub fn stream_thread_reply(
    mut bot: Bot,
    thread: Thread,
    history: Vec<ThreadMessage>,
    skills: Vec<Skill>,
    settings: AppSettings,
    workspace_context: Option<String>,
    volatile_context: Option<String>,
    db: Option<Database>,
    _artifact_hook: Option<ArtifactToolHook>,
    model_override: Option<String>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        if !is_oneshot_helper_bot(&bot) && !is_chat_harness_bot(&bot) {
            if let Some(ref d) = db {
                if let Ok(cd) = crate::bot_code::ensure_bot_code_dir(d, &bot) {
                    bot.code_dir = Some(cd.to_string_lossy().to_string());
                }
            }
        }
        let (provider, model) = resolve_model_with_override(
            &bot,
            &settings,
            thread.workflow.as_ref(),
            model_override.as_deref(),
        );
        let mut sys = resolve_thread_system_prompt(
            &bot,
            &thread,
            &skills,
            &settings,
            workspace_context.as_deref(),
        );
        let thread_project_ids: Vec<String> =
            thread.projects.iter().map(|p| p.id.clone()).collect();
        append_active_lessons_for_context(&mut sys, &bot.id, &thread_project_ids, db.as_ref());
        let valid_code_dir = bot
            .code_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(str::to_string);
        let effective_working_dir: Option<String> = thread
            .acp_working_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(str::to_string)
            .or_else(|| {
                thread
                    .projects
                    .iter()
                    .map(|p| p.path.trim())
                    .find(|s| !s.is_empty() && Path::new(s).is_dir())
                    .map(str::to_string)
            })
            .or_else(|| {
                bot.working_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && Path::new(s).is_dir())
                    .map(str::to_string)
            })
            .or_else(|| valid_code_dir.clone());

        let history_turns = build_thread_history_turns(&history, &bot.id);
        let prompt = format_thread_prompt_from_turns(
            &thread,
            &history_turns,
            &bot.name,
            volatile_context.as_deref(),
        );

        let model_opt = (!model.trim().is_empty()).then_some(model.as_str());
        let worktree_base_canon = thread
            .worktree_base_repo
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| std::fs::canonicalize(s).unwrap_or_else(|_| std::path::PathBuf::from(s)));
        let mut extra_project_dirs: Vec<String> = thread
            .projects
            .iter()
            .map(|p| p.path.trim())
            .filter(|s| {
                if s.is_empty()
                    || !Path::new(s).is_dir()
                    || effective_working_dir.as_deref() == Some(*s)
                {
                    return false;
                }
                if let Some(ref base_canon) = worktree_base_canon {
                    let p_canon =
                        std::fs::canonicalize(s).unwrap_or_else(|_| std::path::PathBuf::from(s));
                    if &p_canon == base_canon {
                        return false;
                    }
                }
                true
            })
            .map(str::to_string)
            .collect();
        if let Some(ref cd) = valid_code_dir {
            if effective_working_dir.as_deref() != Some(cd.as_str())
                && !extra_project_dirs.iter().any(|d| d == cd)
            {
                extra_project_dirs.push(cd.clone());
            }
        }

        let delta_suffix = Some(build_thread_delta_suffix(
            &bot.name,
            volatile_context.as_deref(),
        ));

        if provider == "claude_code" {
            let claude_session_req = if is_oneshot_helper_bot(&bot) {
                None
            } else {
                Some(integrations::ClaudeSessionRequest {
                    scope: format!("thread:{}:{}", thread.id, bot.id),
                    history_turns: history_turns.clone(),
                    delta_suffix: delta_suffix.clone(),
                })
            };
            let result = integrations::stream_claude_code_with_session(
                &sys,
                &prompt,
                model_opt,
                effective_working_dir.as_deref(),
                &extra_project_dirs,
                &settings,
                claude_session_req.as_ref(),
                &tx,
            )
            .await;
            if let Err(err) = result {
                let _ = tx.send(Err(err)).await;
            }
            return;
        }

        let session_req = if is_oneshot_helper_bot(&bot) {
            None
        } else {
            let key = integrations::build_acp_session_key(
                format!("thread:{}:{}", thread.id, bot.id),
                model_opt,
                &sys,
                effective_working_dir.as_deref(),
                &settings,
            );
            Some(integrations::AcpSessionRequest {
                key,
                history_turns,
                delta_suffix,
            })
        };

        let result = integrations::stream_antigravity_acp_with_session(
            &sys,
            &prompt,
            model_opt,
            effective_working_dir.as_deref(),
            &extra_project_dirs,
            &settings,
            session_req.as_ref(),
            &tx,
        )
        .await;

        if let Err(err) = result {
            let _ = tx.send(Err(err)).await;
        }
    });
    rx
}

pub async fn generate_complete_reply_with_context(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
    extra_system_context: Option<String>,
    workspace_bots: Vec<Bot>,
    db: Option<Database>,
) -> Result<String, String> {
    let mut rx = stream_reply_with_context(
        bot,
        history,
        skills,
        settings,
        extra_system_context,
        workspace_bots,
        db,
        None,
        None,
    );
    let mut full = String::new();
    while let Some(chunk) = rx.recv().await {
        full.push_str(&chunk?);
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_effective_provider_model_uses_antigravity_defaults_and_overrides() {
        let mut settings = AppSettings::default();
        settings.antigravity_model = "flash".into();

        let mut bot = Bot {
            id: "bot-1".into(),
            name: "Builder".into(),
            shape: "hexagon".into(),
            color: "#f9670e".into(),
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
            code_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
        };

        // Inherits global antigravity_model when no provider is set
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "flash".to_string())
        );

        // Explicit bot.antigravity_model overrides global default
        bot.antigravity_model = Some("gemini-4-neon-high".into());
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "gemini-4-neon-high".to_string())
        );

        // Falls back to legacy bot.model when both antigravity_model fields are empty
        bot.antigravity_model = None;
        settings.antigravity_model = String::new();
        bot.model = Some("pro".into());
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "pro".to_string())
        );

        // Role defaults: Tech Lead and Builder both default to neon when all explicit fields are empty
        bot.model = None;
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "neon".to_string())
        );

        let mut tech_lead = bot.clone();
        tech_lead.id = "bot-tech-lead".into();
        tech_lead.name = "Tech Lead".into();
        assert_eq!(
            resolve_effective_provider_model(&tech_lead, &settings),
            ("antigravity".to_string(), "neon".to_string())
        );

        // Swarm task tiering: simple+low -> hydrogen, moderate/complex -> neon
        assert_eq!(
            resolve_swarm_model_for_task("simple", "low", None, &settings),
            "hydrogen"
        );
        assert_eq!(
            resolve_swarm_model_for_task("moderate", "medium", None, &settings),
            "neon"
        );
        assert_eq!(
            resolve_swarm_model_for_task("simple", "low", Some("gemini-4-neon-high"), &settings),
            "gemini-4-neon-high"
        );

        let mut claude_bot = bot.clone();
        claude_bot.provider = Some("claude_code".into());
        assert!(is_claude_code_bot(&claude_bot));
        assert_eq!(
            resolve_effective_provider_model(&claude_bot, &settings),
            ("claude_code".to_string(), String::new())
        );
        settings.claude_model = "opus".into();
        assert_eq!(
            resolve_effective_provider_model(&claude_bot, &settings),
            ("claude_code".to_string(), "opus".to_string())
        );
        claude_bot.model = Some("haiku".into());
        assert_eq!(
            resolve_effective_provider_model(&claude_bot, &settings),
            ("claude_code".to_string(), "haiku".to_string())
        );
        claude_bot.model = Some("pro".into());
        assert_eq!(
            resolve_effective_provider_model(&claude_bot, &settings),
            ("claude_code".to_string(), "opus".to_string()),
            "stale non-Claude bot.model falls back to the global Claude model"
        );
    }

    fn make_test_bot(id: &str, name: &str, role: &str) -> Bot {
        Bot {
            id: id.into(),
            name: name.into(),
            shape: "hexagon".into(),
            color: "#f9670e".into(),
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
            role: role.into(),
            provider: None,
            model: None,
            working_dir: None,
            code_dir: None,
            antigravity_model: None,
            computer_target: "local".into(),
        }
    }

    #[test]
    fn test_resolve_system_prompt_includes_bot_code_workspace() {
        let mut bot = make_test_bot("bot-coder", "Coder", "specialist");
        bot.code_dir = Some("/tmp/clankers-test/bots/coder".into());
        let settings = AppSettings::default();
        let prompt = resolve_system_prompt(&bot, &[], &settings, None);
        assert!(prompt.contains("Bot Code Workspace: `/tmp/clankers-test/bots/coder`"));
        assert!(prompt.contains("scripts/"));
        assert!(prompt.contains("data/"));
    }

    fn make_test_thread(parent_thread_id: Option<&str>, decision_id: Option<&str>) -> Thread {
        use crate::models::ThreadParticipant;
        Thread {
            id: "thread-1".into(),
            title: "Prompt Trim".into(),
            slug: "prompt-trim".into(),
            topic: "Tighten system prompts".into(),
            status: "active".into(),
            created_by_bot_id: None,
            origin_message_id: None,
            pinned: false,
            unread_count: 0,
            last_message_preview: String::new(),
            last_message_at: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            participants: vec![
                ThreadParticipant {
                    bot_id: "bot-tech-lead".into(),
                    name: "Tech Lead".into(),
                    shape: "hexagon".into(),
                    color: "#000".into(),
                    role: "specialist".into(),
                    provider: None,
                    is_lead: true,
                    joined_at: String::new(),
                },
                ThreadParticipant {
                    bot_id: "bot-builder".into(),
                    name: "Builder".into(),
                    shape: "square".into(),
                    color: "#000".into(),
                    role: "specialist".into(),
                    provider: None,
                    is_lead: false,
                    joined_at: String::new(),
                },
            ],
            parent_thread_id: parent_thread_id.map(str::to_string),
            parent_message_id: None,
            side_thread_count: 0,
            message_count: 0,
            decision_id: decision_id.map(str::to_string),
            decision_count: 0,
            open_decision_count: 0,
            execution_mode: "orchestrated".into(),
            acp_working_dir: None,
            worktree_branch: None,
            worktree_base_repo: None,
            workflow: None,
            projects: vec![],
            linear_issue_id: None,
            linear_issue_identifier: None,
            linear_issue_url: None,
            linear_team_id: None,
            linear_project_id: None,
        }
    }

    #[test]
    fn test_resolve_thread_system_prompt_preserves_protocol_markers_and_compactness() {
        let settings = AppSettings::default();
        let harness = default_chat_harness_bot();
        assert!(is_chat_harness_bot(&harness));
        assert_eq!(harness.id, CHAT_HARNESS_BOT_ID);
        assert_eq!(harness.name, "Assistant");

        // Model resolution for neutral chat harness: override -> workflow -> settings -> neon
        assert_eq!(
            resolve_model_with_override(&harness, &settings, None, Some("opus")),
            ("claude_code".to_string(), "opus".to_string())
        );
        let simple_wf = crate::models::ThreadWorkflow {
            difficulty: "simple".into(),
            risk: "low".into(),
            ..Default::default()
        };
        assert_eq!(
            resolve_model_with_override(&harness, &settings, Some(&simple_wf), None),
            ("antigravity".to_string(), "hydrogen".to_string())
        );
        assert_eq!(
            resolve_model_with_override(&harness, &settings, None, None),
            ("antigravity".to_string(), "neon".to_string())
        );

        let mut empty_participants_thread = make_test_thread(None, None);
        empty_participants_thread.participants.clear();
        let decision_thread = make_test_thread(Some("thread-0"), Some("dec-1"));
        let sub_thread = make_test_thread(Some("thread-0"), None);

        // Chat harness works cleanly with participants: [] and zero persona/handoff ceremony
        let direct_prompt = resolve_thread_system_prompt(
            &harness,
            &empty_participants_thread,
            &[],
            &settings,
            None,
        );
        assert!(direct_prompt.contains("### Open Decisions"));
        assert!(direct_prompt.contains("Linear ticket and repository context"));
        assert!(!direct_prompt.contains("@Bot Name"));
        assert!(!direct_prompt.contains("@Tech Lead"));
        assert!(!direct_prompt.contains("@QA Reviewer"));
        assert!(!direct_prompt.contains("@Chief of Staff"));
        assert!(!direct_prompt.contains("Plan-Execute"));
        assert!(direct_prompt.contains(USER_FACING_SUMMARY_RULE));
        assert!(direct_prompt.contains(artifacts::ARTIFACT_PROMPT_HINT));
        let direct_section_len = direct_prompt.len() - artifacts::ARTIFACT_PROMPT_HINT.len();
        assert!(
            direct_section_len < 1500,
            "expected compact direct thread prompt, got {direct_section_len} bytes"
        );

        let decision_prompt =
            resolve_thread_system_prompt(&harness, &decision_thread, &[], &settings, None);
        assert!(decision_prompt.contains("decision-resolution"));
        assert!(decision_prompt.contains("implementation-outcome"));

        let sub_prompt =
            resolve_thread_system_prompt(&harness, &sub_thread, &[], &settings, None);
        assert!(sub_prompt.contains("implementation-outcome"));
        assert!(sub_prompt.contains(USER_FACING_SUMMARY_RULE));
    }

    #[test]
    fn test_resolve_system_prompt_bounds_active_skills() {
        let settings = AppSettings::default();
        let bot = make_test_bot("bot-1", "Helper", "specialist");
        let huge_instructions = "x".repeat(MAX_SKILL_INSTRUCTION_CHARS + 200);
        let skills = vec![
            Skill {
                id: "s1".into(),
                bot_id: "bot-1".into(),
                name: "Bounded Skill".into(),
                description: "Short desc".into(),
                instructions: huge_instructions,
                enabled: true,
                created_at: String::new(),
            },
            Skill {
                id: "s2".into(),
                bot_id: "bot-1".into(),
                name: "Disabled Skill".into(),
                description: "Should not appear".into(),
                instructions: "Hidden".into(),
                enabled: false,
                created_at: String::new(),
            },
        ];

        let prompt = resolve_system_prompt(&bot, &skills, &settings, None);
        assert!(prompt.contains("Active skills:\n- Bounded Skill: Short desc ("));
        assert!(prompt.contains("…)"));
        assert!(!prompt.contains("Disabled Skill"));
        assert!(prompt.len() < artifacts::ARTIFACT_PROMPT_HINT.len() + MAX_SKILL_INSTRUCTION_CHARS + 300);
    }

    #[test]
    fn test_truncate_middle_chars() {
        // Short text is returned unchanged
        assert_eq!(truncate_middle_chars("hello", 10), "hello");
        assert_eq!(truncate_middle_chars("hello", 5), "hello");

        // Multi-byte UTF-8 safety (4-byte emoji and 3-byte CJK)
        let multibyte = "🦀".repeat(60) + &"中".repeat(40);
        let truncated_utf8 = truncate_middle_chars(&multibyte, 20);
        assert!(truncated_utf8.starts_with(&"🦀".repeat(12)));
        assert!(truncated_utf8.ends_with(&"中".repeat(8)));
        assert!(truncated_utf8.contains("\n... [80 chars omitted] ...\n"));

        // Long ASCII text with distinct head, middle, and tail
        let long = format!("HEAD-{}-TAIL", "x".repeat(1000));
        let truncated = truncate_middle_chars(&long, 100);
        assert!(truncated.starts_with("HEAD-"));
        assert!(truncated.ends_with("-TAIL"));
        let expected_omitted = long.chars().count() - 100;
        assert!(truncated.contains(&format!("\n... [{expected_omitted} chars omitted] ...\n")));
    }

    fn make_test_dm_message(id: &str, role: &str, content: String) -> Message {
        Message {
            id: id.into(),
            bot_id: "bot-1".into(),
            role: role.into(),
            content,
            reply_to_id: None,
            attachments: vec![],
            card: None,
            reactions: vec![],
            request_id: String::new(),
            created_at: String::new(),
            thread_ref: None,
            artifacts: vec![],
        }
    }

    fn make_test_thread_message(
        id: &str,
        sender_name: &str,
        sender_bot_id: Option<&str>,
        content: String,
    ) -> ThreadMessage {
        ThreadMessage {
            id: id.into(),
            thread_id: "thread-1".into(),
            sender_type: if sender_bot_id.is_some() { "bot" } else { "user" }.into(),
            sender_bot_id: sender_bot_id.map(str::to_string),
            sender_name: sender_name.into(),
            sender_shape: None,
            sender_color: None,
            sender_provider: None,
            content,
            reply_to_id: None,
            mentions: vec![],
            attachments: vec![],
            reactions: vec![],
            metadata: None,
            request_id: String::new(),
            created_at: String::new(),
            side_thread_id: None,
            side_thread_reply_count: 0,
            decision_count: 0,
            open_decision_count: 0,
            artifacts: vec![],
        }
    }

    #[test]
    fn test_build_dm_turns_truncates_older_and_preserves_latest() {
        let older_content = format!("OLD_START_{}_OLD_END", "a".repeat(20_000 - 18));
        let latest_content = format!("NEW_START_{}_NEW_END", "b".repeat(20_000 - 18));
        assert_eq!(older_content.chars().count(), 20_000);
        assert_eq!(latest_content.chars().count(), 20_000);

        let history = vec![
            make_test_dm_message("m1", "user", older_content),
            make_test_dm_message("m2", "user", latest_content.clone()),
        ];

        let turns = build_dm_turns(&history);
        assert_eq!(turns.len(), 2);
        assert!(turns[0].text.starts_with("OLD_START_"));
        assert!(turns[0].text.ends_with("_OLD_END"));
        assert!(turns[0].text.contains("chars omitted] ..."));
        assert!(turns[0].text.chars().count() < 6_100);
        assert_eq!(turns[1].text, latest_content);
    }

    #[test]
    fn test_build_thread_history_turns_truncates_older_and_preserves_latest() {
        let older_content = format!("OLD_START_{}_OLD_END", "c".repeat(20_000 - 18));
        let latest_content = format!("NEW_START_{}_NEW_END", "d".repeat(20_000 - 18));
        assert_eq!(older_content.chars().count(), 20_000);
        assert_eq!(latest_content.chars().count(), 20_000);

        let history = vec![
            make_test_thread_message("tm1", "Alice", None, older_content),
            make_test_thread_message("tm2", "Bob", Some("bot-1"), latest_content.clone()),
        ];

        let turns = build_thread_history_turns(&history, "bot-1");
        assert_eq!(turns.len(), 2);
        assert!(turns[0].formatted.starts_with("[Alice]: OLD_START_"));
        assert!(turns[0].formatted.ends_with("_OLD_END"));
        assert!(turns[0].formatted.contains("chars omitted] ..."));
        assert!(turns[0].formatted.chars().count() < 6_150);
        assert_eq!(turns[1].formatted, format!("[Bob]: {latest_content}"));
    }

    #[test]
    fn test_estimate_active_tokens() {
        let turns = vec![
            integrations::AcpHistoryTurn {
                id: "1".into(),
                formatted: "a".repeat(40),
                is_self_assistant: false,
            },
            integrations::AcpHistoryTurn {
                id: "2".into(),
                formatted: "b".repeat(60),
                is_self_assistant: true,
            },
        ];
        // (20 + 40 + 60) / 4 = 30
        assert_eq!(estimate_active_tokens(&"s".repeat(20), &turns), 30);
    }

    #[test]
    fn test_acp_session_key_hash_stable_across_workflow_updates() {
        use crate::models::{ThreadWorkflow, WorkflowTask};

        let settings = AppSettings::default();
        let tech_lead = make_test_bot("bot-tech-lead", "Tech Lead", "specialist");

        let mut thread_before = make_test_thread(None, None);
        thread_before.workflow = Some(ThreadWorkflow {
            stage: "grilling".into(),
            goal: "Initial goal".into(),
            difficulty: "moderate".into(),
            risk: "medium".into(),
            tasks: vec![WorkflowTask {
                id: "t1".into(),
                title: "Investigate".into(),
                status: "in_progress".into(),
                owner_bot_id: Some("bot-tech-lead".into()),
                owner_bot_name: Some("Tech Lead".into()),
            }],
            ..Default::default()
        });

        let mut thread_after = thread_before.clone();
        if let Some(ref mut wf) = thread_after.workflow {
            wf.stage = "implementing".into();
            wf.tasks[0].status = "done".into();
            wf.tasks.push(WorkflowTask {
                id: "t2".into(),
                title: "Implement feature".into(),
                status: "in_progress".into(),
                owner_bot_id: Some("bot-builder".into()),
                owner_bot_name: Some("Builder".into()),
            });
        }

        let harness = default_chat_harness_bot();
        let sys_before =
            resolve_thread_system_prompt(&harness, &thread_before, &[], &settings, None);
        let sys_after =
            resolve_thread_system_prompt(&harness, &thread_after, &[], &settings, None);
        assert_eq!(sys_before, sys_after);
        assert!(sys_before.contains("parallel tool calls"));

        let key_before = integrations::build_acp_session_key(
            format!("thread:{}:{}", thread_before.id, tech_lead.id),
            None,
            &sys_before,
            None,
            &settings,
        );
        let key_after = integrations::build_acp_session_key(
            format!("thread:{}:{}", thread_after.id, tech_lead.id),
            None,
            &sys_after,
            None,
            &settings,
        );
        assert_eq!(key_before.system_prompt_hash, key_after.system_prompt_hash);

        let turns = build_thread_history_turns(
            &[make_test_thread_message("tm1", "User", None, "Status?".into())],
            &tech_lead.id,
        );
        let volatile_after = "WORKFLOW STAGE: IMPLEMENTING\n- [done] Investigate\n- [in_progress] Implement feature";
        let prompt = format_thread_prompt_from_turns(
            &thread_after,
            &turns,
            &tech_lead.name,
            Some(volatile_after),
        );
        let vc_pos = prompt.find(volatile_after).expect("volatile context in prompt");
        let respond_pos = prompt
            .find("Respond now as Tech Lead.")
            .expect("respond suffix in prompt");
        assert!(vc_pos < respond_pos);

        let delta = build_thread_delta_suffix(&tech_lead.name, Some(volatile_after));
        assert!(delta.starts_with(volatile_after));
        assert!(delta.ends_with("Respond now as Tech Lead."));
    }

    #[test]
    fn test_resolve_model_with_override_precedence() {
        let settings = AppSettings::default();
        let mut bot = make_test_bot("bot-builder", "Builder", "specialist");
        bot.antigravity_model = Some("neon".into());
        let simple_wf = crate::models::ThreadWorkflow {
            difficulty: "simple".into(),
            risk: "low".into(),
            ..Default::default()
        };

        // 1. Without override, simple/low workflow routes to hydrogen
        let (prov_default, model_default) =
            resolve_model_with_override(&bot, &settings, Some(&simple_wf), None);
        assert_eq!(prov_default, "antigravity");
        assert_eq!(model_default, "hydrogen");

        // 2. Explicit "neon" override wins over simple/low workflow difficulty routing
        let (prov_neon, model_neon) =
            resolve_model_with_override(&bot, &settings, Some(&simple_wf), Some("neon"));
        assert_eq!(prov_neon, "antigravity");
        assert_eq!(model_neon, "neon");

        // 3. Explicit Claude model ID overrides provider to claude_code
        let (prov_claude, model_claude) = resolve_model_with_override(
            &bot,
            &settings,
            Some(&simple_wf),
            Some("claude-sonnet-4-6"),
        );
        assert_eq!(prov_claude, "claude_code");
        assert_eq!(model_claude, "claude-sonnet-4-6");

        // 4. Explicit custom ACP model ID overrides bot + settings
        let (prov_acp, model_acp) = resolve_model_with_override(
            &bot,
            &settings,
            Some(&simple_wf),
            Some("gemini-3-pro-high"),
        );
        assert_eq!(prov_acp, "antigravity");
        assert_eq!(model_acp, "gemini-3-pro-high");
    }
}
