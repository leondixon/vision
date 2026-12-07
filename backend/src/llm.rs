use crate::artifacts;
use crate::db::Database;
use crate::integrations;
use crate::models::{
    AppSettings, Artifact, Bot, CardOption, InteractiveCard, Message, Skill, Thread, ThreadMessage,
};
use crate::rex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub fn build_onboarding_greeting(bot: &Bot, user_name: &str) -> (String, InteractiveCard) {
    let first_name = user_name.split_whitespace().next().unwrap_or("there");
    let desc = bot.description.trim();
    let prompt_lower = format!("{} {}", desc, bot.system_prompt).to_lowercase();

    let greeting = if bot.role == "chief_of_staff" {
        format!(
            "Hi {}, I'm {} — your Chief of Staff. Drop any initiative, bug, or research track here and I'll break it down and spin up a focused thread with the right bots.",
            first_name, bot.name
        )
    } else if !desc.is_empty() {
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

    let options = if bot.role == "chief_of_staff" {
        vec![
            CardOption {
                letter: "A".into(),
                label: "Kick off a new multi-bot project thread".into(),
                is_other: false,
            },
            CardOption {
                letter: "B".into(),
                label: "Triage today's priorities and blockers".into(),
                is_other: false,
            },
            CardOption {
                letter: "C".into(),
                label: "Plan a release or launch checklist".into(),
                is_other: false,
            },
            CardOption {
                letter: "D".into(),
                label: "Something else".into(),
                is_other: true,
            },
        ]
    } else if prompt_lower.contains("code")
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

pub fn is_rex_bot(bot: &Bot) -> bool {
    bot.provider
        .as_deref()
        .map(str::trim)
        .is_some_and(|p| p.eq_ignore_ascii_case("rex"))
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

    if is_rex_bot(bot) {
        let cmd = bot
            .rex_command
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("claude")
            .to_string();
        return ("rex".to_string(), cmd);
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
            if is_tech_lead_bot(bot) {
                "pro"
            } else if is_builder_bot(bot) {
                "flash"
            } else {
                ""
            }
        })
        .to_string();

    ("antigravity".to_string(), model)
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
    if let Some(extra) = extra_context {
        if !extra.trim().is_empty() {
            parts.push(extra.trim().to_string());
        }
    }
    let active_skills: Vec<String> = skills
        .iter()
        .filter(|s| s.enabled)
        .map(|s| format!("- {}: {} ({})", s.name, s.description, s.instructions))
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
    let guidance = if is_main_thread {
        "The user only sees concise status updates and decisions that need their input in this main thread (raw bot-to-bot chatter is hidden). Keep your status update brief (1-3 sentences on what you did, what is in progress, or what is blocked). Tag teammates with `@Bot Name` when handing off a concrete next step behind the scenes, and put any user-facing choices or questions under a `### Open Decisions` heading using `- **Title**: context/options` bullets."
    } else if thread.decision_id.is_some() {
        "You are in a dedicated side thread to settle a decision. Keep all discussion, trade-offs, and back-and-forth concise and focused inside this side thread—do NOT emit implementation-outcome blocks or repeat chat into the main thread. Once the user clearly selects or confirms an option, conclude your confirmation with a fenced `decision-resolution` block containing only a crisp 1–2 sentence summary of the chosen decision outcome so Clankers automatically resolves the decision and posts only that outcome to the main thread."
    } else {
        "Keep your response concise, actionable, and collaborative. You can tag teammates with `@Bot Name` when handing off a concrete next step. When this sub-chat agrees on and completes an implementation (edits, fixes, or deliverables), conclude with a crisp, user-facing summary of what functionality or behavior was added, changed, or fixed in plain language (optionally inside a fenced `implementation-outcome` block) so the outcome is automatically posted to the main thread—omit file paths, commit SHAs, symbol names, diff stats, and raw test logs because Guide already covers all file-level technicals."
    };

    let has_tech_lead = thread.participants.iter().any(|p| {
        p.bot_id == "bot-tech-lead"
            || p.bot_id == "bot-antigravity"
            || p.name.trim().eq_ignore_ascii_case("tech lead")
    });
    let has_builder = thread.participants.iter().any(|p| {
        p.bot_id == "bot-builder"
            || p.bot_id == "bot-claude-code"
            || p.name.trim().eq_ignore_ascii_case("builder")
    });

    let mut extra = format!(
        "You are participating in a multi-bot thread: #{} ({}).\n\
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
    );
    if has_tech_lead && has_builder {
        if bot.role == "chief_of_staff" {
            extra.push_str(
                "\n\nPlan-Execute team workflow: For engineering/implementation work, delegate **only to @Tech Lead** first (do NOT tag @Builder in the same turn—@Tech Lead plans read-only and guides @Builder). You may route independent non-engineering research to @Researcher. When specialists hand back completed, verified work to you, write a short, user-facing final summary of ONLY what functionality was added, changed, or fixed (2–5 concise plain-language bullets; briefly note \"verified\" in a phrase if relevant). Omit file paths, `file://` links, commit SHAs, function/symbol names, insertion/deletion counts, and verbose test output—Guide already covers all file-level technicals. Never include raw code blocks or test scripts, and do NOT tag anyone else.",
            );
        } else if is_tech_lead_bot(bot) {
            extra.push_str(
                "\n\nPlan-Execute Planner & Reviewer role (higher intelligence): Investigate read-only, produce a concrete step-by-step plan naming target files/symbols, exact verification commands, and `Re-plan if:` triggers, and organize planned steps along very atomic commit boundaries separating core behavior changes from refactors, styling, and tests, then hand off execution by tagging @Builder. When producing your plan and handing off to @Builder, break the defined work into concrete logical implementation & verification steps matching the actual atomic units being built (no fixed 3–6 limit) and append a fenced ```task-updates JSON object `{\"replace\": true, \"tasks\": [{\"title\": \"...\", \"status\": \"done | in_progress | pending\", \"owner\": \"Tech Lead | Builder | QA Reviewer\"}]}` (mark completed planning/spec steps `\"done\"`, the active next step `\"in_progress\"`, and remaining steps `\"pending\"`). When @Builder hands back, review their diff/verification results and either send targeted fixes back to @Builder, hand to @QA Reviewer, or—once verified and complete—hand back to @Chief of Staff (or if Chief of Staff is not in the thread, write a short, user-facing final summary of ONLY what functionality was added, changed, or fixed in 2–5 concise plain-language bullets—briefly noting \"verified\" in a phrase if relevant—omitting file paths, `file://` links, commit SHAs, function/symbol names, insertion/deletion counts, and verbose test output since Guide already covers all file-level technicals; never include raw code blocks or test scripts, and do NOT tag anyone else).",
            );
        } else if is_builder_bot(bot) {
            extra.push_str(
                "\n\nPlan-Execute Executor role (fast execution): Wait for @Tech Lead's plan on non-trivial changes, execute each step faithfully without re-planning, verify with builds/tests, and in git repositories make very atomic commits per verified logical step using conventional subjects (`feat:`, `fix:`, `security:`, `refactor:`, `style:`, `test:`, `docs:`, `chore:`) so Guide can isolate important changes per file (never push unless explicitly asked). Emit lightweight fenced ```task-updates JSON blocks as each logical step starts or completes (`[{\"title\": \"...\", \"status\": \"done\"}, {\"title\": \"...\", \"status\": \"in_progress\"}]`), and if starting multi-step work directly without @Tech Lead, break it into concrete logical steps first using `{\"replace\": true, \"tasks\": [...]}` (no fixed 3–6 limit). Always hand back to @Tech Lead with concrete results if a `Re-plan if:` trigger hits, when blocked, or when ready for final review.",
            );
        }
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

fn build_dm_turns(history: &[Message]) -> Vec<LlmTurn> {
    let lookup: HashMap<&str, &str> = history
        .iter()
        .map(|m| (m.id.as_str(), m.content.as_str()))
        .collect();

    history
        .iter()
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
        .map(|m| {
            let prefix = build_reply_prefix(m.reply_to_id.as_deref(), &lookup);
            let text = if m.content.trim().is_empty() && !m.attachments.is_empty() {
                let names: Vec<&str> = m
                    .attachments
                    .iter()
                    .map(|a| a.original_name.as_str())
                    .collect();
                format!("{}[Attached: {}]", prefix, names.join(", "))
            } else {
                format!("{}{}", prefix, m.content)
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
    history
        .iter()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
        .map(|m| {
            let body = if m.content.trim().is_empty() {
                let names: Vec<&str> = m
                    .attachments
                    .iter()
                    .map(|a| a.original_name.as_str())
                    .collect();
                format!("[Attached: {}]", names.join(", "))
            } else {
                m.content.trim().to_string()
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
    lines.push(format!("Respond now as {}.", bot_name));
    lines.join("\n\n")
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
// Public Streaming Entrypoints (Antigravity ACP, Claude Code CLI, Rex)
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

fn clankers_local_api_url() -> String {
    let port: u16 = std::env::var("CLANKERS_PORT")
        .or_else(|_| std::env::var("PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(47821);
    format!("http://127.0.0.1:{port}")
}

fn build_rex_runtime_env(
    thread_id: Option<&str>,
    session_label: &str,
    bot: &Bot,
    block_label: &str,
) -> Vec<(String, String)> {
    let mut env = vec![
        ("CLANKERS_API_URL".to_string(), clankers_local_api_url()),
        ("CLANKERS_BOT_ID".to_string(), bot.id.clone()),
        ("CLANKERS_BOT_LABEL".to_string(), block_label.to_string()),
        (
            "CLANKERS_REX_SESSION".to_string(),
            session_label.to_string(),
        ),
    ];
    if let Some(tid) = thread_id.map(str::trim).filter(|s| !s.is_empty()) {
        env.push(("CLANKERS_THREAD_ID".to_string(), tid.to_string()));
    }
    if let Ok(token) = std::env::var("CLANKERS_AUTH_TOKEN") {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            env.push(("CLANKERS_AUTH_TOKEN".to_string(), trimmed.to_string()));
        }
    }
    env
}

fn build_rex_peer_instructions(peer_labels: &[String]) -> Option<String> {
    if peer_labels.is_empty() {
        return None;
    }
    Some(format!(
        "[Rex Multi-Bot Coordination]\n\
         Peers in this Rex session: {}.\n\
         - Send a mediated message to a peer (also recorded in the thread): clankers-rex-msg <peer-label> \"<msg>\"\n\
         - Inspect a peer's terminal output: rex capture -b <peer-label>",
        peer_labels.join(", ")
    ))
}

fn resolve_rex_working_dir(preferred: Option<&str>) -> PathBuf {
    preferred
        .map(str::trim)
        .filter(|s| !s.is_empty() && Path::new(s).is_dir())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_rex_turn(
    settings: &AppSettings,
    session_label: &str,
    block_label: &str,
    bot_command: &str,
    cwd: &Path,
    extra_env: &[(String, String)],
    prompt: &str,
    tx: &mpsc::Sender<Result<String, String>>,
) {
    let (delta_tx, mut delta_rx) = mpsc::unbounded_channel::<String>();
    let forward_tx = tx.clone();
    let forwarder = tokio::spawn(async move {
        let mut streamed_any = false;
        while let Some(chunk) = delta_rx.recv().await {
            if !chunk.is_empty() {
                streamed_any = true;
                if forward_tx.send(Ok(chunk)).await.is_err() {
                    break;
                }
            }
        }
        streamed_any
    });

    let result = rex::run_rex_bot_turn(
        settings,
        session_label,
        block_label,
        bot_command,
        cwd,
        extra_env,
        prompt,
        Some(delta_tx),
    )
    .await;

    let streamed_any = forwarder.await.unwrap_or(false);
    match result {
        Ok(final_text) => {
            if !streamed_any && !final_text.trim().is_empty() {
                let _ = tx.send(Ok(final_text)).await;
            }
        }
        Err(err) => {
            let _ = tx.send(Err(err)).await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn stream_reply_with_context(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
    extra_system_context: Option<String>,
    _workspace_bots: Vec<Bot>,
    db: Option<Database>,
    _artifact_hook: Option<ArtifactToolHook>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (_provider, model) = resolve_effective_provider_model(&bot, &settings);
        let mut sys = resolve_system_prompt(&bot, &skills, &settings, extra_system_context.as_deref());
        append_active_lessons_for_bot(&mut sys, &bot.id, db.as_ref());
        let turns = build_dm_turns(&history);
        let prompt = format_dm_prompt_from_turns(&turns);

        if is_rex_bot(&bot) {
            let block_label = rex::bot_block_label(&bot);
            let session_label = format!("clankers-dm-{block_label}");
            let bot_command = bot
                .rex_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("claude")
                .to_string();
            let cwd = resolve_rex_working_dir(bot.working_dir.as_deref());
            let extra_env = build_rex_runtime_env(None, &session_label, &bot, &block_label);
            let rex_prompt = if !bot.description.trim().is_empty() {
                format!(
                    "[Role: {} — {}]\n\n{}",
                    bot.name,
                    bot.description.trim(),
                    prompt
                )
            } else {
                prompt
            };
            dispatch_rex_turn(
                &settings,
                &session_label,
                &block_label,
                &bot_command,
                &cwd,
                &extra_env,
                &rex_prompt,
                &tx,
            )
            .await;
            return;
        }

        let model_opt = (!model.trim().is_empty()).then_some(model.as_str());

        if is_claude_code_bot(&bot) {
            let result = integrations::stream_claude_code(
                &sys,
                &prompt,
                model_opt,
                bot.working_dir.as_deref(),
                &[],
                &settings,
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
                bot.working_dir.as_deref(),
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
            bot.working_dir.as_deref(),
            &[],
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
    bot: Bot,
    thread: Thread,
    history: Vec<ThreadMessage>,
    skills: Vec<Skill>,
    settings: AppSettings,
    workspace_context: Option<String>,
    db: Option<Database>,
    _artifact_hook: Option<ArtifactToolHook>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (_provider, model) = resolve_effective_provider_model(&bot, &settings);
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
            .or_else(|| bot.working_dir.clone());

        let history_turns = build_thread_history_turns(&history, &bot.id);
        let prompt = format_thread_prompt_from_turns(&thread, &history_turns, &bot.name);

        if is_rex_bot(&bot) {
            let session_label = rex::thread_session_label(&thread);
            let block_label = rex::bot_block_label(&bot);
            if let Some(database) = db.as_ref() {
                let _ = database.set_thread_rex_session_label(&thread.id, &session_label);
            }
            let bot_command = bot
                .rex_command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("claude")
                .to_string();
            let cwd = resolve_rex_working_dir(effective_working_dir.as_deref());
            let extra_env =
                build_rex_runtime_env(Some(&thread.id), &session_label, &bot, &block_label);

            let mut peer_labels: Vec<String> = Vec::new();
            for p in &thread.participants {
                if p.bot_id == bot.id {
                    continue;
                }
                let label = db
                    .as_ref()
                    .and_then(|d| d.get_bot(&p.bot_id).ok().flatten())
                    .map(|b| rex::bot_block_label(&b))
                    .unwrap_or_else(|| {
                        let mut slug = String::new();
                        let mut prev_dash = false;
                        for ch in p.name.trim().chars() {
                            if ch.is_ascii_alphanumeric() {
                                slug.push(ch.to_ascii_lowercase());
                                prev_dash = false;
                            } else if !prev_dash && !slug.is_empty() {
                                slug.push('-');
                                prev_dash = true;
                            }
                        }
                        slug.trim_matches('-').to_string()
                    });
                if !label.is_empty() && !peer_labels.contains(&label) {
                    peer_labels.push(label);
                }
            }

            let rex_prompt = match build_rex_peer_instructions(&peer_labels) {
                Some(instr) => format!("{instr}\n\n{prompt}"),
                None => prompt,
            };

            dispatch_rex_turn(
                &settings,
                &session_label,
                &block_label,
                &bot_command,
                &cwd,
                &extra_env,
                &rex_prompt,
                &tx,
            )
            .await;
            return;
        }

        let model_opt = (!model.trim().is_empty()).then_some(model.as_str());
        let extra_project_dirs: Vec<String> = thread
            .projects
            .iter()
            .map(|p| p.path.trim())
            .filter(|s| {
                !s.is_empty()
                    && Path::new(s).is_dir()
                    && effective_working_dir.as_deref() != Some(*s)
            })
            .map(str::to_string)
            .collect();

        if is_claude_code_bot(&bot) {
            let result = integrations::stream_claude_code(
                &sys,
                &prompt,
                model_opt,
                effective_working_dir.as_deref(),
                &extra_project_dirs,
                &settings,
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
                delta_suffix: Some(format!("Respond now as {}.", bot.name)),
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
            antigravity_model: None,
            computer_target: "local".into(),
            rex_command: None,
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

        // Role defaults: Tech Lead -> pro, Builder -> flash when all explicit fields are empty
        bot.model = None;
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "flash".to_string())
        );

        let mut tech_lead = bot.clone();
        tech_lead.id = "bot-tech-lead".into();
        tech_lead.name = "Tech Lead".into();
        assert_eq!(
            resolve_effective_provider_model(&tech_lead, &settings),
            ("antigravity".to_string(), "pro".to_string())
        );

        // Rex provider returns ("rex", rex_command or default "claude")
        let mut rex_bot = bot.clone();
        rex_bot.provider = Some("rex".into());
        rex_bot.rex_command = None;
        assert!(is_rex_bot(&rex_bot));
        assert_eq!(
            resolve_effective_provider_model(&rex_bot, &settings),
            ("rex".to_string(), "claude".to_string())
        );
        rex_bot.rex_command = Some("agy".into());
        assert_eq!(
            resolve_effective_provider_model(&rex_bot, &settings),
            ("rex".to_string(), "agy".to_string())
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

    #[test]
    fn test_build_rex_peer_instructions() {
        assert!(build_rex_peer_instructions(&[]).is_none());
        let instr = build_rex_peer_instructions(&["tech-lead".into(), "qa".into()]).unwrap();
        assert!(instr.contains("clankers-rex-msg <peer-label>"));
        assert!(instr.contains("rex capture -b <peer-label>"));
        assert!(instr.contains("tech-lead, qa"));
    }
}
