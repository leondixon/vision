use crate::artifacts;
use crate::computer;
use crate::db::Database;
use crate::integrations;
use crate::macos;
use crate::models::{
    AppSettings, Artifact, Attachment, Bot, CardOption, CreateArtifactReq, InteractiveCard,
    MacQueryReq, Message, Skill, Thread, ThreadMessage, UpdateBotReq,
};
use crate::orchestrator;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::mpsc;

const MAX_TOOL_ROUNDS: usize = 4;
const MAX_IMAGE_ATTACH_BYTES: usize = 5 * 1024 * 1024;
const MAX_TEXT_ATTACH_BYTES: usize = 32 * 1024;

fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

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

pub fn resolve_effective_provider_model(bot: &Bot, settings: &AppSettings) -> (String, String) {
    let settings_provider = settings.provider.trim();
    let bot_provider = bot
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|s| !((*s == "antigravity" || *s == "pi") && settings.agent_engine == "claude"))
        .filter(|s| !((*s == "claude_code" || *s == "pi") && settings.agent_engine == "antigravity"))
        .filter(|s| !((*s == "claude_code" || *s == "antigravity") && settings.agent_engine == "pi"));

    let raw_provider = bot_provider.unwrap_or(settings_provider);
    let provider = if matches!(raw_provider, "antigravity" | "pi")
        && settings.agent_engine == "claude"
    {
        "claude_code".to_string()
    } else if settings.agent_engine == "antigravity"
        && matches!(
            raw_provider,
            "" | "local_smart" | "claude_code" | "antigravity" | "pi"
        )
    {
        "antigravity".to_string()
    } else if settings.agent_engine == "pi"
        && matches!(
            raw_provider,
            "" | "local_smart" | "claude_code" | "antigravity" | "pi"
        )
    {
        "pi".to_string()
    } else {
        raw_provider.to_string()
    };

    let model = if provider == "claude_code" || provider == "anthropic" {
        bot.claude_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                bot.model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && integrations::is_valid_claude_model(s))
            })
            .or_else(|| {
                let cm = settings.claude_model.trim();
                if !cm.is_empty() {
                    Some(cm)
                } else {
                    None
                }
            })
            .or_else(|| {
                let sm = settings.model.trim();
                if !sm.is_empty() && integrations::is_valid_claude_model(sm) {
                    Some(sm)
                } else {
                    None
                }
            })
            .unwrap_or("sonnet")
            .to_string()
    } else if provider == "antigravity" {
        bot.antigravity_model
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
            .unwrap_or("")
            .to_string()
    } else if provider == "pi" {
        bot.pi_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let pm = settings.pi_model.trim();
                if !pm.is_empty() {
                    Some(pm)
                } else {
                    None
                }
            })
            .unwrap_or("")
            .to_string()
    } else {
        bot.model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if provider == settings_provider {
                    settings.model.trim()
                } else {
                    ""
                }
            })
            .to_string()
    };

    (provider, model)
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
    } else {
        "Keep your response concise, actionable, and collaborative. You can tag teammates with `@Bot Name` when handing off a concrete next step."
    };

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
    if let Some(ws) = workspace_context {
        if !ws.trim().is_empty() {
            extra.push_str("\n\n");
            extra.push_str(ws.trim());
        }
    }
    resolve_system_prompt(bot, skills, settings, Some(&extra))
}

pub(crate) fn effective_api_key_for(provider: &str, settings: &AppSettings) -> String {
    if let Some(k) = settings.provider_keys.get(provider) {
        if !k.trim().is_empty() {
            return k.trim().to_string();
        }
    }
    if !settings.api_key.trim().is_empty() && settings.provider == provider {
        return settings.api_key.trim().to_string();
    }
    match provider {
        "xai" => env::var("XAI_API_KEY").unwrap_or_default(),
        "openai" => env::var("OPENAI_API_KEY").unwrap_or_default(),
        "anthropic" => env::var("ANTHROPIC_API_KEY").unwrap_or_default(),
        _ => String::new(),
    }
}

pub(crate) fn effective_base_url_for(provider: &str, settings: &AppSettings) -> String {
    if let Some(u) = settings.provider_base_urls.get(provider) {
        if !u.trim().is_empty() {
            return u.trim().trim_end_matches('/').to_string();
        }
    }
    if !settings.base_url.trim().is_empty() && settings.provider == provider {
        return settings.base_url.trim().trim_end_matches('/').to_string();
    }
    String::new()
}

fn anthropic_messages_url(base_url: &str) -> String {
    if base_url.is_empty() {
        return "https://api.anthropic.com/v1/messages".to_string();
    }
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1/messages") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/messages")
    } else {
        format!("{trimmed}/v1/messages")
    }
}

fn anthropic_models_url(base_url: &str) -> String {
    if base_url.is_empty() {
        return "https://api.anthropic.com/v1/models".to_string();
    }
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1/models") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1/messages") {
        format!("{}/models", trimmed.trim_end_matches("/messages"))
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/models")
    } else {
        format!("{trimmed}/v1/models")
    }
}

#[derive(Debug, Clone)]
struct LlmTurn {
    role: String,
    text: String,
    attachments: Vec<Attachment>,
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
                role: m.role.clone(),
                text,
                attachments: m.attachments.clone(),
            }
        })
        .collect()
}

fn build_thread_turns(history: &[ThreadMessage], bot_id: &str) -> Vec<LlmTurn> {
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
            let is_self = m.sender_bot_id.as_deref() == Some(bot_id);
            let role = if is_self { "assistant" } else { "user" }.to_string();
            let prefix = build_reply_prefix(m.reply_to_id.as_deref(), &lookup);
            let body = if m.content.trim().is_empty() && !m.attachments.is_empty() {
                let names: Vec<&str> = m
                    .attachments
                    .iter()
                    .map(|a| a.original_name.as_str())
                    .collect();
                format!("[Attached: {}]", names.join(", "))
            } else {
                m.content.clone()
            };
            let text = if is_self {
                format!("{}{}", prefix, body)
            } else {
                format!("{}[{}]: {}", prefix, m.sender_name, body)
            };
            LlmTurn {
                role,
                text,
                attachments: m.attachments.clone(),
            }
        })
        .collect()
}

fn is_supported_llm_image(att: &Attachment) -> Option<&'static str> {
    let mime = att.mime.to_lowercase();
    if mime == "image/png" {
        return Some("image/png");
    }
    if mime == "image/jpeg" || mime == "image/jpg" {
        return Some("image/jpeg");
    }
    if mime == "image/gif" {
        return Some("image/gif");
    }
    if mime == "image/webp" {
        return Some("image/webp");
    }
    let ext = att
        .filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn is_text_attachment(att: &Attachment) -> bool {
    let mime = att.mime.to_lowercase();
    if mime.starts_with("text/") || mime == "application/json" || mime == "image/svg+xml" {
        return true;
    }
    let ext = att
        .filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();
    matches!(
        ext.as_str(),
        "txt" | "md" | "json" | "csv" | "ts" | "js" | "rs" | "py" | "html" | "css" | "toml" | "yaml" | "yml" | "svg"
    )
}

fn load_attachment_bytes(attachments_dir: &Path, filename: &str) -> Option<Vec<u8>> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return None;
    }
    fs::read(attachments_dir.join(filename)).ok()
}

fn format_turn_for_openai(turn: &LlmTurn, attachments_dir: Option<&Path>) -> Value {
    let Some(dir) = attachments_dir else {
        return json!({ "role": turn.role, "content": turn.text });
    };
    if turn.attachments.is_empty() {
        return json!({ "role": turn.role, "content": turn.text });
    }

    let mut text_body = turn.text.clone();
    let mut image_parts: Vec<Value> = Vec::new();

    for att in &turn.attachments {
        if let Some(media_type) = is_supported_llm_image(att) {
            if let Some(bytes) = load_attachment_bytes(dir, &att.filename) {
                if bytes.len() <= MAX_IMAGE_ATTACH_BYTES {
                    let b64 = STANDARD.encode(&bytes);
                    image_parts.push(json!({
                        "type": "image_url",
                        "image_url": { "url": format!("data:{};base64,{}", media_type, b64) }
                    }));
                }
            }
        } else if is_text_attachment(att) {
            if let Some(bytes) = load_attachment_bytes(dir, &att.filename) {
                let slice = if bytes.len() > MAX_TEXT_ATTACH_BYTES {
                    &bytes[..MAX_TEXT_ATTACH_BYTES]
                } else {
                    &bytes[..]
                };
                let snippet = String::from_utf8_lossy(slice);
                text_body.push_str(&format!(
                    "\n\n[Attachment: {}]\n```\n{}\n```",
                    att.original_name, snippet
                ));
            }
        }
    }

    if image_parts.is_empty() {
        json!({ "role": turn.role, "content": text_body })
    } else {
        let mut parts = vec![json!({ "type": "text", "text": text_body })];
        parts.extend(image_parts);
        json!({ "role": turn.role, "content": parts })
    }
}

fn format_turns_for_anthropic(turns: &[LlmTurn], attachments_dir: Option<&Path>) -> Vec<Value> {
    // Anthropic requires messages to start with "user" and strictly alternate user/assistant.
    let mut normalized: Vec<(String, Vec<Value>)> = Vec::new();

    for turn in turns {
        let role = if turn.role == "assistant" {
            "assistant".to_string()
        } else {
            "user".to_string()
        };

        // Drop leading assistant messages before the first user message
        if normalized.is_empty() && role == "assistant" {
            continue;
        }

        let mut text_body = turn.text.clone();
        let mut blocks: Vec<Value> = Vec::new();

        if let Some(dir) = attachments_dir {
            for att in &turn.attachments {
                if let Some(media_type) = is_supported_llm_image(att) {
                    if let Some(bytes) = load_attachment_bytes(dir, &att.filename) {
                        if bytes.len() <= MAX_IMAGE_ATTACH_BYTES {
                            let b64 = STANDARD.encode(&bytes);
                            blocks.push(json!({
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": media_type,
                                    "data": b64
                                }
                            }));
                        }
                    }
                } else if is_text_attachment(att) {
                    if let Some(bytes) = load_attachment_bytes(dir, &att.filename) {
                        let slice = if bytes.len() > MAX_TEXT_ATTACH_BYTES {
                            &bytes[..MAX_TEXT_ATTACH_BYTES]
                        } else {
                            &bytes[..]
                        };
                        let snippet = String::from_utf8_lossy(slice);
                        text_body.push_str(&format!(
                            "\n\n[Attachment: {}]\n```\n{}\n```",
                            att.original_name, snippet
                        ));
                    }
                }
            }
        }

        if !text_body.trim().is_empty() || blocks.is_empty() {
            blocks.push(json!({ "type": "text", "text": text_body }));
        }

        if let Some(last) = normalized.last_mut() {
            if last.0 == role {
                last.1.extend(blocks);
                continue;
            }
        }
        normalized.push((role, blocks));
    }

    if normalized.is_empty() {
        normalized.push((
            "user".to_string(),
            vec![json!({ "type": "text", "text": "Hello" })],
        ));
    }

    normalized
        .into_iter()
        .map(|(role, blocks)| {
            if blocks.len() == 1 && blocks[0]["type"] == "text" {
                json!({ "role": role, "content": blocks[0]["text"] })
            } else {
                json!({ "role": role, "content": blocks })
            }
        })
        .collect()
}

fn format_dm_prompt(history: &[Message]) -> String {
    let turns = build_dm_turns(history);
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

fn format_thread_prompt(thread: &Thread, history: &[ThreadMessage], bot_name: &str) -> String {
    let mut lines = Vec::new();
    lines.push(format!("Thread: #{} — {}", thread.slug, thread.title));
    if !thread.topic.trim().is_empty() {
        lines.push(format!("Topic: {}", thread.topic.trim()));
    }
    lines.push("Recent messages:".to_string());
    for m in history
        .iter()
        .rev()
        .take(20)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        if m.content.trim().is_empty() && m.attachments.is_empty() {
            continue;
        }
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
        lines.push(format!("[{}]: {}", m.sender_name, body));
    }
    lines.push(format!("Respond now as {}.", bot_name));
    lines.join("\n\n")
}

// ============================================================================
// Tool Calling Support (run_computer_command, query_macos_app, open_website, create_artifact)
// ============================================================================

#[derive(Clone)]
pub struct ArtifactToolHook {
    pub scope_type: String,
    pub scope_id: Option<String>,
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

struct ToolContext {
    db: Database,
    bot: Bot,
    settings: AppSettings,
    working_dir_override: Option<String>,
    scope_type: String,
    scope_id: Option<String>,
    artifact_tx: Option<mpsc::Sender<(Artifact, bool)>>,
    created_artifact_ids: Arc<Mutex<Vec<String>>>,
}

fn openai_tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "run_computer_command",
                "description": "Run a shell command in the bot's workspace directory. Respects user execution permissions (auto-runs safe read-only commands when enabled, or queues for approval).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Shell command to execute" }
                    },
                    "required": ["command"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "query_macos_app",
                "description": "Query a connected macOS app (notes, reminders, calendar, contacts, messages) in read-only mode.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "app": { "type": "string", "description": "App id: notes, reminders, calendar, contacts, or messages" },
                        "query": { "type": "string", "description": "Optional search query (e.g. contact name)" }
                    },
                    "required": ["app"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "open_website",
                "description": "Open a website URL (http:// or https://) or a local static site directory (containing index.html) inside the user's in-app Viewer pane.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Short display title for the viewer tab" },
                        "url": { "type": "string", "description": "External or localhost http:// or https:// URL to open" },
                        "path": { "type": "string", "description": "Relative or absolute path to a local static site directory (or index.html) inside the workspace" },
                        "auto_open": { "type": "boolean", "description": "Whether to open the viewer pane immediately (default true)" }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "create_artifact",
                "description": "Create and display an artifact (markdown spec, design doc, HTML/SVG interactive preview, code/JSON/text document, or workspace file) in the user's in-app Viewer pane.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Display title for the artifact" },
                        "kind": {
                            "type": "string",
                            "enum": ["markdown", "html", "svg", "code", "json", "text", "website", "file"],
                            "description": "Artifact type (e.g. markdown for specs, html/svg for live previews, code/json for source files)"
                        },
                        "content": { "type": "string", "description": "Inline text/markdown/HTML/SVG/code content for the artifact" },
                        "path": { "type": "string", "description": "Workspace file or directory path to open as a live file-backed artifact" },
                        "url": { "type": "string", "description": "Optional http:// or https:// URL when kind is website" },
                        "language": { "type": "string", "description": "Optional syntax language (e.g. typescript, rust, json)" },
                        "auto_open": { "type": "boolean", "description": "Whether to open the viewer pane immediately (default true)" }
                    },
                    "required": ["title"]
                }
            }
        }
    ])
}

fn anthropic_tool_definitions() -> Value {
    json!([
        {
            "name": "run_computer_command",
            "description": "Run a shell command in the bot's workspace directory. Respects user execution permissions (auto-runs safe read-only commands when enabled, or queues for approval).",
            "input_schema": {
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Shell command to execute" }
                },
                "required": ["command"]
            }
        },
        {
            "name": "query_macos_app",
            "description": "Query a connected macOS app (notes, reminders, calendar, contacts, messages) in read-only mode.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "app": { "type": "string", "description": "App id: notes, reminders, calendar, contacts, or messages" },
                    "query": { "type": "string", "description": "Optional search query (e.g. contact name)" }
                },
                "required": ["app"]
            }
        },
        {
            "name": "open_website",
            "description": "Open a website URL (http:// or https://) or a local static site directory (containing index.html) inside the user's in-app Viewer pane.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Short display title for the viewer tab" },
                    "url": { "type": "string", "description": "External or localhost http:// or https:// URL to open" },
                    "path": { "type": "string", "description": "Relative or absolute path to a local static site directory (or index.html) inside the workspace" },
                    "auto_open": { "type": "boolean", "description": "Whether to open the viewer pane immediately (default true)" }
                }
            }
        },
        {
            "name": "create_artifact",
            "description": "Create and display an artifact (markdown spec, design doc, HTML/SVG interactive preview, code/JSON/text document, or workspace file) in the user's in-app Viewer pane.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Display title for the artifact" },
                    "kind": {
                        "type": "string",
                        "enum": ["markdown", "html", "svg", "code", "json", "text", "website", "file"],
                        "description": "Artifact type (e.g. markdown for specs, html/svg for live previews, code/json for source files)"
                    },
                    "content": { "type": "string", "description": "Inline text/markdown/HTML/SVG/code content for the artifact" },
                    "path": { "type": "string", "description": "Workspace file or directory path to open as a live file-backed artifact" },
                    "url": { "type": "string", "description": "Optional http:// or https:// URL when kind is website" },
                    "language": { "type": "string", "description": "Optional syntax language (e.g. typescript, rust, json)" },
                    "auto_open": { "type": "boolean", "description": "Whether to open the viewer pane immediately (default true)" }
                },
                "required": ["title"]
            }
        }
    ])
}

async fn execute_tool_call(ctx: &ToolContext, name: &str, args: &Value) -> String {
    match name {
        "run_computer_command" => {
            let cmd = args["command"].as_str().unwrap_or("").trim();
            if cmd.is_empty() {
                return json!({ "ok": false, "error": "Command cannot be empty" }).to_string();
            }
            if ctx.settings.execution_mode == "Off" {
                return json!({
                    "ok": false,
                    "error": "Computer execution is disabled in Settings → Computer."
                })
                .to_string();
            }
            let cwd = computer::resolve_working_dir(
                ctx.working_dir_override.as_deref(),
                &ctx.bot,
                &ctx.settings,
            );
            let cwd_str = cwd.to_string_lossy().to_string();

            if ctx.settings.execution_mode == "Auto-approve safe tasks"
                && computer::is_safe_auto_command(cmd)
            {
                let log = ctx
                    .db
                    .insert_computer_log(&ctx.bot.id, cmd, &cwd_str, "running")
                    .ok();
                let _ = ctx.db.update_bot(
                    &ctx.bot.id,
                    UpdateBotReq {
                        computer_status: Some("awake".to_string()),
                        ..Default::default()
                    },
                );
                let (ok, exit_code, stdout, stderr) = computer::execute_command(cmd, &cwd).await;
                let final_status = if ok { "completed" } else { "failed" };
                if let Some(l) = log {
                    let _ = ctx.db.update_computer_log_result(
                        &l.id,
                        final_status,
                        exit_code,
                        &stdout,
                        &stderr,
                    );
                }
                json!({
                    "ok": ok,
                    "exit_code": exit_code,
                    "stdout": stdout,
                    "stderr": stderr
                })
                .to_string()
            } else {
                let _ = ctx
                    .db
                    .insert_computer_log(&ctx.bot.id, cmd, &cwd_str, "pending_approval");
                json!({
                    "ok": false,
                    "queued_for_approval": true,
                    "detail": "Command queued for user approval in the Computer drawer."
                })
                .to_string()
            }
        }
        "query_macos_app" => {
            let app = args["app"].as_str().unwrap_or("").trim().to_string();
            let query = args["query"].as_str().map(|s| s.to_string());
            let resp = macos::query_mac_app(&ctx.db, &ctx.settings, MacQueryReq { app, query }).await;
            serde_json::to_string(&resp).unwrap_or_else(|_| "{\"ok\":false}".to_string())
        }
        "open_website" | "create_artifact" => {
            let url = args["url"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let path = args["path"]
                .as_str()
                .or_else(|| args["file_path"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let content = args["content"].as_str().map(str::to_string);
            let language = args["language"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let auto_open = args["auto_open"].as_bool().unwrap_or(true);

            let title = args["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| {
                    path.as_deref().and_then(|p| {
                        Path::new(p)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(str::to_string)
                    })
                })
                .or_else(|| url.clone())
                .unwrap_or_else(|| {
                    if name == "open_website" {
                        "Website".to_string()
                    } else {
                        "Artifact".to_string()
                    }
                });

            let (source_type, kind) = if let Some(_) = url {
                (
                    "url".to_string(),
                    args["kind"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("website")
                        .to_string(),
                )
            } else if let Some(ref p) = path {
                let default_kind = if name == "open_website" {
                    "website".to_string()
                } else {
                    let (inferred, _) = artifacts::infer_kind_and_language(Path::new(p));
                    inferred.to_string()
                };
                let kind = args["kind"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or(default_kind);
                let source_type = if name == "open_website" || kind == "website" {
                    "directory".to_string()
                } else {
                    "file".to_string()
                };
                (source_type, kind)
            } else if content.is_some() {
                (
                    "inline".to_string(),
                    args["kind"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("markdown")
                        .to_string(),
                )
            } else {
                return json!({
                    "ok": false,
                    "error": "Provide at least one of `url`, `path`, or `content`."
                })
                .to_string();
            };

            let req = CreateArtifactReq {
                scope_type: ctx.scope_type.clone(),
                scope_id: ctx.scope_id.clone(),
                message_id: None,
                created_by_bot_id: Some(ctx.bot.id.clone()),
                title,
                kind,
                source_type,
                url,
                file_path: path,
                content,
                language,
                pinned: false,
            };

            match artifacts::create_validated_artifact(&ctx.db, req) {
                Ok(mut art) => {
                    let _ = artifacts::hydrate_artifact_content(&ctx.db, &mut art);
                    if let Ok(mut ids) = ctx.created_artifact_ids.lock() {
                        ids.push(art.id.clone());
                    }
                    if let Some(ref tx) = ctx.artifact_tx {
                        let _ = tx.send((art.clone(), auto_open)).await;
                    }
                    json!({
                        "ok": true,
                        "artifact_id": art.id,
                        "title": art.title,
                        "kind": art.kind,
                        "source_type": art.source_type,
                        "url": art.url,
                        "preview_url": art.preview_url
                    })
                    .to_string()
                }
                Err((_status, err)) => json!({ "ok": false, "error": err }).to_string(),
            }
        }
        other => json!({ "ok": false, "error": format!("Unknown tool: {other}") }).to_string(),
    }
}

// ============================================================================
// Public Streaming Entrypoints
// ============================================================================

pub fn stream_reply_with_context(
    bot: Bot,
    history: Vec<Message>,
    skills: Vec<Skill>,
    settings: AppSettings,
    extra_system_context: Option<String>,
    workspace_bots: Vec<Bot>,
    db: Option<Database>,
    artifact_hook: Option<ArtifactToolHook>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (provider, model) = resolve_effective_provider_model(&bot, &settings);
        let api_key = effective_api_key_for(&provider, &settings);
        let base_url = effective_base_url_for(&provider, &settings);
        let sys = resolve_system_prompt(&bot, &skills, &settings, extra_system_context.as_deref());
        let turns = build_dm_turns(&history);
        let attachments_dir = db.as_ref().map(|d| d.attachments_dir.clone());
        let tool_ctx = db.map(|d| {
            let (scope_type, scope_id, artifact_tx, created_artifact_ids) = match artifact_hook {
                Some(h) => (
                    h.scope_type,
                    h.scope_id,
                    h.artifact_tx,
                    h.created_artifact_ids,
                ),
                None => (
                    "bot".to_string(),
                    Some(bot.id.clone()),
                    None,
                    Arc::new(Mutex::new(Vec::new())),
                ),
            };
            ToolContext {
                db: d,
                bot: bot.clone(),
                settings: settings.clone(),
                working_dir_override: None,
                scope_type,
                scope_id,
                artifact_tx,
                created_artifact_ids,
            }
        });

        let result = match provider.as_str() {
            "claude_code" => {
                let prompt = format_dm_prompt(&history);
                integrations::stream_claude_code(
                    &sys,
                    &prompt,
                    Some(model.as_str()),
                    bot.working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "antigravity" => {
                let prompt = format_dm_prompt(&history);
                let model_opt = (!model.trim().is_empty()).then_some(model.as_str());
                integrations::stream_antigravity_acp(
                    &sys,
                    &prompt,
                    model_opt,
                    bot.working_dir.as_deref(),
                    &[],
                    &settings,
                    &tx,
                )
                .await
            }
            "pi" => {
                let prompt = format_dm_prompt(&history);
                let model_opt = (!model.trim().is_empty()).then_some(model.as_str());
                integrations::stream_pi(
                    &sys,
                    &prompt,
                    model_opt,
                    bot.working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "xai" => {
                if api_key.is_empty() {
                    Err("No API key configured for xAI. Add one in Settings → AI Models.".to_string())
                } else {
                    let url = if base_url.is_empty() {
                        "https://api.x.ai/v1/chat/completions".to_string()
                    } else {
                        format!("{base_url}/chat/completions")
                    };
                    let effective_model = if model.is_empty() { "grok-3-mini" } else { &model };
                    stream_openai_compat(
                        &url,
                        &api_key,
                        effective_model,
                        &sys,
                        &turns,
                        attachments_dir.as_deref(),
                        tool_ctx.as_ref(),
                        &tx,
                    )
                    .await
                }
            }
            "openai" => {
                if api_key.is_empty() {
                    Err("No API key configured for OpenAI. Add one in Settings → AI Models.".to_string())
                } else {
                    let url = if base_url.is_empty() {
                        "https://api.openai.com/v1/chat/completions".to_string()
                    } else {
                        format!("{base_url}/chat/completions")
                    };
                    let effective_model = if model.is_empty() { "gpt-4o-mini" } else { &model };
                    stream_openai_compat(
                        &url,
                        &api_key,
                        effective_model,
                        &sys,
                        &turns,
                        attachments_dir.as_deref(),
                        tool_ctx.as_ref(),
                        &tx,
                    )
                    .await
                }
            }
            "anthropic" => {
                if api_key.is_empty() {
                    Err("No API key configured for Anthropic. Add one in Settings → AI Models.".to_string())
                } else {
                    let url = anthropic_messages_url(&base_url);
                    stream_anthropic(
                        &url,
                        &api_key,
                        &model,
                        &sys,
                        &turns,
                        attachments_dir.as_deref(),
                        tool_ctx.as_ref(),
                        &tx,
                    )
                    .await
                }
            }
            "ollama" => {
                let url = if base_url.is_empty() {
                    "http://localhost:11434/api/chat".to_string()
                } else {
                    format!("{base_url}/api/chat")
                };
                stream_ollama(&url, &model, &sys, &turns, attachments_dir.as_deref(), &tx).await
            }
            "local_smart" | "" => {
                stream_local_smart(&bot, &history, &skills, &settings, &workspace_bots, &tx).await
            }
            other => Err(format!("Unknown provider: {other}")),
        };

        if let Err(err) = result {
            let _ = tx.send(Err(err)).await;
        }
    });
    rx
}

pub fn stream_thread_reply(
    bot: Bot,
    thread: Thread,
    history: Vec<ThreadMessage>,
    skills: Vec<Skill>,
    settings: AppSettings,
    workspace_context: Option<String>,
    db: Option<Database>,
    artifact_hook: Option<ArtifactToolHook>,
) -> mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let (provider, model) = resolve_effective_provider_model(&bot, &settings);
        let api_key = effective_api_key_for(&provider, &settings);
        let base_url = effective_base_url_for(&provider, &settings);
        let sys = resolve_thread_system_prompt(
            &bot,
            &thread,
            &skills,
            &settings,
            workspace_context.as_deref(),
        );
        let turns = build_thread_turns(&history, &bot.id);
        let attachments_dir = db.as_ref().map(|d| d.attachments_dir.clone());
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
        let tool_ctx = db.map(|d| {
            let root_id = thread
                .parent_thread_id
                .clone()
                .unwrap_or_else(|| thread.id.clone());
            let (scope_type, scope_id, artifact_tx, created_artifact_ids) = match artifact_hook {
                Some(h) => (
                    h.scope_type,
                    h.scope_id,
                    h.artifact_tx,
                    h.created_artifact_ids,
                ),
                None => (
                    "thread".to_string(),
                    Some(root_id),
                    None,
                    Arc::new(Mutex::new(Vec::new())),
                ),
            };
            ToolContext {
                db: d,
                bot: bot.clone(),
                settings: settings.clone(),
                working_dir_override: effective_working_dir.clone(),
                scope_type,
                scope_id,
                artifact_tx,
                created_artifact_ids,
            }
        });

        let result = match provider.as_str() {
            "claude_code" => {
                let prompt = format_thread_prompt(&thread, &history, &bot.name);
                integrations::stream_claude_code(
                    &sys,
                    &prompt,
                    Some(model.as_str()),
                    effective_working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "antigravity" => {
                let prompt = format_thread_prompt(&thread, &history, &bot.name);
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
                integrations::stream_antigravity_acp(
                    &sys,
                    &prompt,
                    model_opt,
                    effective_working_dir.as_deref(),
                    &extra_project_dirs,
                    &settings,
                    &tx,
                )
                .await
            }
            "pi" => {
                let prompt = format_thread_prompt(&thread, &history, &bot.name);
                let model_opt = (!model.trim().is_empty()).then_some(model.as_str());
                integrations::stream_pi(
                    &sys,
                    &prompt,
                    model_opt,
                    effective_working_dir.as_deref(),
                    &settings,
                    &tx,
                )
                .await
            }
            "xai" => {
                if api_key.is_empty() {
                    Err("No API key configured for xAI. Add one in Settings → AI Models.".to_string())
                } else {
                    let url = if base_url.is_empty() {
                        "https://api.x.ai/v1/chat/completions".to_string()
                    } else {
                        format!("{base_url}/chat/completions")
                    };
                    let effective_model = if model.is_empty() { "grok-3-mini" } else { &model };
                    stream_openai_compat(
                        &url,
                        &api_key,
                        effective_model,
                        &sys,
                        &turns,
                        attachments_dir.as_deref(),
                        tool_ctx.as_ref(),
                        &tx,
                    )
                    .await
                }
            }
            "openai" => {
                if api_key.is_empty() {
                    Err("No API key configured for OpenAI. Add one in Settings → AI Models.".to_string())
                } else {
                    let url = if base_url.is_empty() {
                        "https://api.openai.com/v1/chat/completions".to_string()
                    } else {
                        format!("{base_url}/chat/completions")
                    };
                    let effective_model = if model.is_empty() { "gpt-4o-mini" } else { &model };
                    stream_openai_compat(
                        &url,
                        &api_key,
                        effective_model,
                        &sys,
                        &turns,
                        attachments_dir.as_deref(),
                        tool_ctx.as_ref(),
                        &tx,
                    )
                    .await
                }
            }
            "anthropic" => {
                if api_key.is_empty() {
                    Err("No API key configured for Anthropic. Add one in Settings → AI Models.".to_string())
                } else {
                    let url = anthropic_messages_url(&base_url);
                    stream_anthropic(
                        &url,
                        &api_key,
                        &model,
                        &sys,
                        &turns,
                        attachments_dir.as_deref(),
                        tool_ctx.as_ref(),
                        &tx,
                    )
                    .await
                }
            }
            "ollama" => {
                let url = if base_url.is_empty() {
                    "http://localhost:11434/api/chat".to_string()
                } else {
                    format!("{base_url}/api/chat")
                };
                stream_ollama(&url, &model, &sys, &turns, attachments_dir.as_deref(), &tx).await
            }
            "local_smart" | "" => stream_local_thread_smart(&bot, &thread, &history, &tx).await,
            other => Err(format!("Unknown provider: {other}")),
        };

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

// ============================================================================
// UTF-8-Safe Line Reader Helper
// ============================================================================

fn drain_complete_lines(byte_buf: &mut Vec<u8>) -> Vec<String> {
    let mut lines = Vec::new();
    while let Some(pos) = byte_buf.iter().position(|&b| b == b'\n') {
        let mut line_bytes: Vec<u8> = byte_buf.drain(..=pos).collect();
        // Pop trailing '\n' and optional '\r'
        if line_bytes.last() == Some(&b'\n') {
            line_bytes.pop();
        }
        if line_bytes.last() == Some(&b'\r') {
            line_bytes.pop();
        }
        lines.push(String::from_utf8_lossy(&line_bytes).into_owned());
    }
    lines
}

// ============================================================================
// OpenAI / xAI Compatible Streaming + Tool Loop
// ============================================================================

#[derive(Default)]
struct OpenAiToolCallAcc {
    id: String,
    name: String,
    arguments: String,
}

#[allow(clippy::too_many_arguments)]
async fn stream_openai_compat(
    url: &str,
    api_key: &str,
    model: &str,
    sys: &str,
    turns: &[LlmTurn],
    attachments_dir: Option<&Path>,
    tool_ctx: Option<&ToolContext>,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut msgs = vec![json!({ "role": "system", "content": sys })];
    for t in turns {
        msgs.push(format_turn_for_openai(t, attachments_dir));
    }

    let client = shared_http_client();
    let tools = tool_ctx.map(|_| openai_tool_definitions());

    for _round in 0..=MAX_TOOL_ROUNDS {
        let mut payload = json!({
            "model": model,
            "messages": msgs,
            "stream": true
        });
        if let Some(ref t) = tools {
            payload["tools"] = t.clone();
        }

        let resp = client
            .post(url)
            .bearer_auth(api_key)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Request failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("Provider returned {status}: {body}"));
        }

        let mut stream = resp.bytes_stream();
        let mut byte_buf: Vec<u8> = Vec::new();
        let mut assistant_text = String::new();
        let mut tool_calls: Vec<OpenAiToolCallAcc> = Vec::new();
        let mut finished = false;

        while let Some(item) = stream.next().await {
            let bytes = item.map_err(|e| e.to_string())?;
            byte_buf.extend_from_slice(&bytes);
            for raw_line in drain_complete_lines(&mut byte_buf) {
                let line = raw_line.trim();
                let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                    continue;
                };
                if data == "[DONE]" {
                    finished = true;
                    break;
                }
                if let Ok(v) = serde_json::from_str::<Value>(data) {
                    if let Some(err_msg) = v["error"]["message"].as_str() {
                        return Err(format!("Provider stream error: {err_msg}"));
                    }
                    let delta = &v["choices"][0]["delta"];
                    if let Some(text) = delta["content"].as_str() {
                        if !text.is_empty() {
                            assistant_text.push_str(text);
                            let _ = tx.send(Ok(text.to_string())).await;
                        }
                    }
                    if let Some(tcs) = delta["tool_calls"].as_array() {
                        for tc in tcs {
                            let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                            while tool_calls.len() <= idx {
                                tool_calls.push(OpenAiToolCallAcc::default());
                            }
                            if let Some(id) = tc["id"].as_str() {
                                tool_calls[idx].id.push_str(id);
                            }
                            if let Some(name) = tc["function"]["name"].as_str() {
                                tool_calls[idx].name.push_str(name);
                            }
                            if let Some(args) = tc["function"]["arguments"].as_str() {
                                tool_calls[idx].arguments.push_str(args);
                            }
                        }
                    }
                }
            }
            if finished {
                break;
            }
        }

        if tool_calls.is_empty() || tool_ctx.is_none() {
            return Ok(());
        }

        let ctx = tool_ctx.unwrap();
        let tc_json: Vec<Value> = tool_calls
            .iter()
            .map(|tc| {
                json!({
                    "id": tc.id,
                    "type": "function",
                    "function": {
                        "name": tc.name,
                        "arguments": tc.arguments
                    }
                })
            })
            .collect();
        msgs.push(json!({
            "role": "assistant",
            "content": if assistant_text.is_empty() { Value::Null } else { json!(assistant_text) },
            "tool_calls": tc_json
        }));

        for tc in &tool_calls {
            let parsed_args: Value = serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
            let tool_output = execute_tool_call(ctx, &tc.name, &parsed_args).await;
            msgs.push(json!({
                "role": "tool",
                "tool_call_id": tc.id,
                "content": tool_output
            }));
        }
    }

    Ok(())
}

// ============================================================================
// Anthropic Streaming + Tool Loop
// ============================================================================

struct AnthropicToolUseAcc {
    id: String,
    name: String,
    input_json: String,
}

#[allow(clippy::too_many_arguments)]
async fn stream_anthropic(
    url: &str,
    api_key: &str,
    model: &str,
    sys: &str,
    turns: &[LlmTurn],
    attachments_dir: Option<&Path>,
    tool_ctx: Option<&ToolContext>,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut msgs = format_turns_for_anthropic(turns, attachments_dir);

    let effective_model = if model.is_empty() || !model.starts_with("claude") {
        "claude-sonnet-4-6"
    } else {
        model
    };

    let client = shared_http_client();
    let tools = tool_ctx.map(|_| anthropic_tool_definitions());

    for _round in 0..=MAX_TOOL_ROUNDS {
        let mut payload = json!({
            "model": effective_model,
            "max_tokens": 4096,
            "system": sys,
            "messages": msgs,
            "stream": true
        });
        if let Some(ref t) = tools {
            payload["tools"] = t.clone();
        }

        let resp = client
            .post(url)
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Anthropic request failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(format!("Anthropic returned {status}: {body}"));
        }

        let mut stream = resp.bytes_stream();
        let mut byte_buf: Vec<u8> = Vec::new();
        let mut current_event = String::new();
        let mut assistant_text = String::new();
        let mut tool_uses: Vec<AnthropicToolUseAcc> = Vec::new();
        let mut active_tool_idx: Option<usize> = None;

        while let Some(item) = stream.next().await {
            let bytes = item.map_err(|e| e.to_string())?;
            byte_buf.extend_from_slice(&bytes);
            for raw_line in drain_complete_lines(&mut byte_buf) {
                let line = raw_line.trim();
                if let Some(ev) = line.strip_prefix("event:").map(str::trim) {
                    current_event = ev.to_string();
                    continue;
                }
                let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                    continue;
                };
                if let Ok(v) = serde_json::from_str::<Value>(data) {
                    if current_event == "error" || v["type"] == "error" {
                        let msg = v["error"]["message"]
                            .as_str()
                            .unwrap_or("Anthropic stream error");
                        return Err(format!("Anthropic error: {msg}"));
                    }
                    match v["type"].as_str() {
                        Some("content_block_start") => {
                            if v["content_block"]["type"] == "tool_use" {
                                let id = v["content_block"]["id"]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_string();
                                let name = v["content_block"]["name"]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_string();
                                tool_uses.push(AnthropicToolUseAcc {
                                    id,
                                    name,
                                    input_json: String::new(),
                                });
                                active_tool_idx = Some(tool_uses.len() - 1);
                            } else {
                                active_tool_idx = None;
                            }
                        }
                        Some("content_block_delta") => {
                            if let Some(delta) = v["delta"]["text"].as_str() {
                                if !delta.is_empty() {
                                    assistant_text.push_str(delta);
                                    let _ = tx.send(Ok(delta.to_string())).await;
                                }
                            } else if let Some(partial) = v["delta"]["partial_json"].as_str() {
                                if let Some(idx) = active_tool_idx {
                                    tool_uses[idx].input_json.push_str(partial);
                                }
                            }
                        }
                        Some("content_block_stop") => {
                            active_tool_idx = None;
                        }
                        _ => {}
                    }
                }
            }
        }

        if tool_uses.is_empty() || tool_ctx.is_none() {
            return Ok(());
        }

        let ctx = tool_ctx.unwrap();
        let mut assistant_blocks: Vec<Value> = Vec::new();
        if !assistant_text.is_empty() {
            assistant_blocks.push(json!({ "type": "text", "text": assistant_text }));
        }
        let mut tool_results: Vec<Value> = Vec::new();
        for tu in &tool_uses {
            let input_val: Value =
                serde_json::from_str(&tu.input_json).unwrap_or_else(|_| json!({}));
            assistant_blocks.push(json!({
                "type": "tool_use",
                "id": tu.id,
                "name": tu.name,
                "input": input_val
            }));
            let out = execute_tool_call(ctx, &tu.name, &input_val).await;
            tool_results.push(json!({
                "type": "tool_result",
                "tool_use_id": tu.id,
                "content": out
            }));
        }
        msgs.push(json!({ "role": "assistant", "content": assistant_blocks }));
        msgs.push(json!({ "role": "user", "content": tool_results }));
    }

    Ok(())
}

// ============================================================================
// Ollama Streaming
// ============================================================================

async fn stream_ollama(
    url: &str,
    model: &str,
    sys: &str,
    turns: &[LlmTurn],
    attachments_dir: Option<&Path>,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut msgs = vec![json!({ "role": "system", "content": sys })];
    for t in turns {
        let mut text = t.text.clone();
        let mut images: Vec<String> = Vec::new();
        if let Some(dir) = attachments_dir {
            for att in &t.attachments {
                if is_supported_llm_image(att).is_some() {
                    if let Some(bytes) = load_attachment_bytes(dir, &att.filename) {
                        if bytes.len() <= MAX_IMAGE_ATTACH_BYTES {
                            images.push(STANDARD.encode(&bytes));
                        }
                    }
                } else if is_text_attachment(att) {
                    if let Some(bytes) = load_attachment_bytes(dir, &att.filename) {
                        let slice = if bytes.len() > MAX_TEXT_ATTACH_BYTES {
                            &bytes[..MAX_TEXT_ATTACH_BYTES]
                        } else {
                            &bytes[..]
                        };
                        text.push_str(&format!(
                            "\n\n[Attachment: {}]\n```\n{}\n```",
                            att.original_name,
                            String::from_utf8_lossy(slice)
                        ));
                    }
                }
            }
        }
        let mut msg = json!({ "role": t.role, "content": text });
        if !images.is_empty() {
            msg["images"] = json!(images);
        }
        msgs.push(msg);
    }

    let client = shared_http_client();
    let resp = client
        .post(url)
        .json(&json!({
            "model": if model.is_empty() { "llama3.2" } else { model },
            "messages": msgs,
            "stream": true
        }))
        .send()
        .await
        .map_err(|e| format!("Ollama request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("Ollama returned {status}: {body}"));
    }

    let mut stream = resp.bytes_stream();
    let mut byte_buf: Vec<u8> = Vec::new();
    while let Some(item) = stream.next().await {
        let bytes = item.map_err(|e| e.to_string())?;
        byte_buf.extend_from_slice(&bytes);
        for raw_line in drain_complete_lines(&mut byte_buf) {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                if let Some(err_msg) = v["error"].as_str() {
                    return Err(format!("Ollama error: {err_msg}"));
                }
                if let Some(delta) = v["message"]["content"].as_str() {
                    if !delta.is_empty() {
                        let _ = tx.send(Ok(delta.to_string())).await;
                    }
                }
                if v["done"].as_bool() == Some(true) {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

// ============================================================================
// Local Smart Mode
// ============================================================================

async fn stream_local_smart(
    bot: &Bot,
    history: &[Message],
    skills: &[Skill],
    settings: &AppSettings,
    workspace_bots: &[Bot],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    tokio::time::sleep(Duration::from_millis(450)).await;

    let first_name = settings
        .user_name
        .split_whitespace()
        .next()
        .unwrap_or("there");
    let last_user = history.iter().rev().find(|m| m.role == "user").cloned();

    let reply = if bot.role == "chief_of_staff" {
        let user_text = last_user
            .as_ref()
            .map(|m| m.content.as_str())
            .unwrap_or("");
        orchestrator::synthesize_local_chief_plan(user_text, workspace_bots)
    } else if let Some(msg) = last_user {
        let lower = msg.content.trim().to_lowercase();
        if lower.contains("3 words") || lower.contains("three words") {
            format!("Hello there, {}!", first_name)
        } else if lower == "hi" || lower == "hello" || lower == "hey" {
            format!("Hey {}! What are we working on today?", first_name)
        } else if !msg.attachments.is_empty() && msg.content.trim().is_empty() {
            let names: Vec<String> = msg
                .attachments
                .iter()
                .map(|a| format!("`{}`", a.original_name))
                .collect();
            format!(
                "Got {} — I've saved it to our Library. Tell me what you'd like me to check or extract from it.",
                names.join(", ")
            )
        } else if lower.contains("testing out new ideas") {
            "Love it. Drop an idea or rough workflow here, and I'll help you prototype it step by step — or turn it into a reusable skill in **Knowledge**.".to_string()
        } else if lower.contains("code reviews") || lower.contains("qa") {
            "Ready for QA and code reviews! Paste a diff, URL, or screenshot anytime, or toggle a scheduled routine in my **Activity** drawer to run checks automatically.".to_string()
        } else if lower.contains("daily routines") || lower.contains("messages") {
            "Sounds good — you can connect apps from the bottom-left **Connect apps** menu and set up a recurring routine in my **Activity** tab so I keep you updated automatically.".to_string()
        } else if lower.contains("research") {
            format!(
                "I'm ready to dig into research questions with you, {}. Ask anything, or configure an **xAI Grok**, **OpenAI**, **Anthropic**, **Claude Code**, **Antigravity**, or **Ollama** model in **Settings → AI Models**.",
                first_name
            )
        } else if lower.contains("code") || lower.contains("rust") || lower.contains("svelte") {
            format!(
                "Here's a quick note from **{}**: I'm running on the local Rust backend (`axum` + `rusqlite`). You can connect a live xAI Grok, OpenAI, Anthropic, Claude Code, Antigravity, or Ollama model anytime in **Settings → AI Models**.",
                bot.name
            )
        } else if lower.contains("routine") || lower.contains("schedule") {
            "You can add or trigger routines right from my **Activity** drawer (click my name pill at the top). I'll run enabled routines on schedule and flag new updates with a blue unread dot.".to_string()
        } else {
            let skill_note = if !skills.is_empty() {
                format!(
                    " (using {} active {})",
                    skills.iter().filter(|s| s.enabled).count(),
                    if skills.len() == 1 { "skill" } else { "skills" }
                )
            } else {
                String::new()
            };
            format!(
                "Got it, {}! As **{}**{}, I noted: \"{}\". Add an API key or connect Claude Code / Antigravity in **Settings** whenever you want full live inference.",
                first_name,
                bot.name,
                skill_note,
                msg.content.trim()
            )
        }
    } else {
        format!(
            "Routine check complete for **{}** — everything looks healthy and up to date.",
            bot.name
        )
    };

    for w in reply.split_inclusive(' ') {
        if tx.send(Ok(w.to_string())).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

async fn stream_local_thread_smart(
    bot: &Bot,
    thread: &Thread,
    history: &[ThreadMessage],
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    tokio::time::sleep(Duration::from_millis(320)).await;

    let last_msg = history
        .iter()
        .rev()
        .find(|m| m.sender_bot_id.as_deref() != Some(bot.id.as_str()))
        .map(|m| m.content.trim())
        .unwrap_or("");
    let snippet: String = last_msg.chars().take(120).collect();

    let reply = if bot.role == "chief_of_staff" {
        let specialists: Vec<String> = thread
            .participants
            .iter()
            .filter(|p| p.bot_id != bot.id)
            .take(2)
            .map(|p| format!("@{}", p.name))
            .collect();
        if specialists.is_empty() {
            format!(
                "Got it — tracking \"{}\" in **#{}**. Invite any specialist bot with `@Bot Name` when you want to delegate.",
                snippet, thread.slug
            )
        } else {
            format!(
                "On it for **#{}**. {} — please pick up \"{}\" and report back with concrete findings.",
                thread.slug,
                specialists.join(" "),
                snippet
            )
        }
    } else {
        format!(
            "**{}** checking in on **#{}**: noted \"{}\". Ready to execute my part — configure a live model or integration in **Settings** for full tool-backed responses.",
            bot.name, thread.slug, snippet
        )
    };

    for w in reply.split_inclusive(' ') {
        if tx.send(Ok(w.to_string())).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(18)).await;
    }
    Ok(())
}

// ============================================================================
// Provider Connection Testing
// ============================================================================

pub async fn test_provider_connection(settings: &AppSettings) -> Result<String, String> {
    let provider = settings.provider.as_str();
    let api_key = effective_api_key_for(provider, settings);
    let base_url = effective_base_url_for(provider, settings);
    let client = shared_http_client();

    match provider {
        "local_smart" => Ok("Local Smart Mode is active (no API key required).".to_string()),
        "claude_code" => {
            let check = integrations::check_claude_code(settings).await;
            if check.available {
                Ok(check.detail)
            } else {
                Err(check.detail)
            }
        }
        "antigravity" => {
            let check = integrations::check_antigravity(settings).await;
            if check.available {
                Ok(check.detail)
            } else {
                Err(check.detail)
            }
        }
        "pi" => {
            let check = integrations::check_pi(settings).await;
            if check.available {
                Ok(check.detail)
            } else {
                Err(check.detail)
            }
        }
        "ollama" => {
            let url = if base_url.is_empty() {
                "http://localhost:11434/api/tags".to_string()
            } else {
                format!("{base_url}/api/tags")
            };
            let resp = client
                .get(&url)
                .timeout(Duration::from_secs(5))
                .send()
                .await
                .map_err(|e| format!("Cannot reach Ollama: {e}"))?;
            if resp.status().is_success() {
                Ok("Connected to local Ollama.".to_string())
            } else {
                Err(format!("Ollama returned status {}", resp.status()))
            }
        }
        "xai" | "openai" => {
            if api_key.is_empty() {
                return Err("API key is empty.".to_string());
            }
            let base = if !base_url.is_empty() {
                base_url
            } else if provider == "xai" {
                "https://api.x.ai/v1".to_string()
            } else {
                "https://api.openai.com/v1".to_string()
            };
            let resp = client
                .get(format!("{base}/models"))
                .bearer_auth(&api_key)
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .map_err(|e| format!("Connection error: {e}"))?;
            if resp.status().is_success() {
                Ok(format!("Connected to {} successfully.", provider.to_uppercase()))
            } else {
                Err(format!("Provider returned {}", resp.status()))
            }
        }
        "anthropic" => {
            if api_key.is_empty() {
                return Err("Anthropic API key is empty.".to_string());
            }
            let url = anthropic_models_url(&base_url);
            let resp = client
                .get(&url)
                .header("x-api-key", &api_key)
                .header("anthropic-version", "2023-06-01")
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .map_err(|e| format!("Anthropic connection error: {e}"))?;
            if resp.status().is_success() {
                Ok("Connected to Anthropic successfully.".to_string())
            } else {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                Err(format!("Anthropic returned {status}: {body}"))
            }
        }
        other => Err(format!("Unknown provider: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_utf8_split_across_chunks() {
        // Emoji '🚀' is 4 bytes: F0 9F 9A 80
        let line = "data: {\"text\":\"hello 🚀\"}\n".as_bytes();
        let mut buf = Vec::new();
        // Split right in the middle of the 4-byte emoji
        let split_at = line.len() - 4;
        buf.extend_from_slice(&line[..split_at]);
        assert!(drain_complete_lines(&mut buf).is_empty());
        buf.extend_from_slice(&line[split_at..]);
        let lines = drain_complete_lines(&mut buf);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], "data: {\"text\":\"hello 🚀\"}");
    }

    #[test]
    fn test_anthropic_normalizes_leading_assistant_messages() {
        let turns = vec![
            LlmTurn {
                role: "assistant".into(),
                text: "Welcome!".into(),
                attachments: vec![],
            },
            LlmTurn {
                role: "user".into(),
                text: "Hi".into(),
                attachments: vec![],
            },
            LlmTurn {
                role: "user".into(),
                text: "More context".into(),
                attachments: vec![],
            },
        ];
        let msgs = format_turns_for_anthropic(&turns, None);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["role"], "user");
    }

    #[test]
    fn test_provider_keys_and_base_urls_do_not_leak() {
        let mut settings = AppSettings::default();
        settings.provider = "xai".into();
        settings.api_key = "xai-global-key".into();
        settings.base_url = "https://custom.xai.local/v1".into();
        settings
            .provider_keys
            .insert("openai".into(), "sk-openai-per-bot".into());
        settings
            .provider_base_urls
            .insert("anthropic".into(), "https://proxy.anthropic.local".into());

        assert_eq!(effective_api_key_for("xai", &settings), "xai-global-key");
        assert_eq!(
            effective_api_key_for("openai", &settings),
            "sk-openai-per-bot"
        );
        assert_eq!(
            effective_base_url_for("xai", &settings),
            "https://custom.xai.local/v1"
        );
        // xAI base_url must NOT leak to OpenAI
        assert_eq!(effective_base_url_for("openai", &settings), "");
        assert_eq!(
            effective_base_url_for("anthropic", &settings),
            "https://proxy.anthropic.local"
        );
    }

    #[tokio::test]
    async fn test_open_website_and_create_artifact_tools() {
        let db = Database::open_in_memory().unwrap();
        let bot = db
            .create_bot(crate::models::CreateBotReq {
                name: "Tool Bot".into(),
                shape: "hexagon".into(),
                color: "#1884fc".into(),
                description: String::new(),
                system_prompt: String::new(),
                role: None,
                provider: None,
                model: None,
                working_dir: None,
                claude_model: None,
                antigravity_model: None,
                pi_model: None,
            })
            .unwrap();
        let (art_tx, mut art_rx) = mpsc::channel(8);
        let hook = ArtifactToolHook::new("bot", Some(bot.id.clone()), Some(art_tx));
        let ctx = ToolContext {
            db: db.clone(),
            bot: bot.clone(),
            settings: AppSettings::default(),
            working_dir_override: None,
            scope_type: hook.scope_type.clone(),
            scope_id: hook.scope_id.clone(),
            artifact_tx: hook.artifact_tx.clone(),
            created_artifact_ids: hook.created_artifact_ids.clone(),
        };

        // 1. open_website rejects javascript:
        let bad = execute_tool_call(
            &ctx,
            "open_website",
            &json!({ "title": "Bad", "url": "javascript:alert(1)" }),
        )
        .await;
        let bad_v: Value = serde_json::from_str(&bad).unwrap();
        assert_eq!(bad_v["ok"], false);

        // 2. open_website succeeds for https://
        let ok_web = execute_tool_call(
            &ctx,
            "open_website",
            &json!({ "title": "Rust Docs", "url": "https://doc.rust-lang.org" }),
        )
        .await;
        let ok_web_v: Value = serde_json::from_str(&ok_web).unwrap();
        assert_eq!(ok_web_v["ok"], true);
        let (emitted_web, auto_open) = art_rx.recv().await.unwrap();
        assert_eq!(emitted_web.kind, "website");
        assert!(auto_open);

        // 3. create_artifact creates inline markdown spec
        let ok_spec = execute_tool_call(
            &ctx,
            "create_artifact",
            &json!({
                "title": "Auth Spec",
                "kind": "markdown",
                "content": "# Auth\n\nUse JWTs.",
                "auto_open": false
            }),
        )
        .await;
        let ok_spec_v: Value = serde_json::from_str(&ok_spec).unwrap();
        assert_eq!(ok_spec_v["ok"], true);
        let (emitted_spec, spec_auto) = art_rx.recv().await.unwrap();
        assert_eq!(emitted_spec.title, "Auth Spec");
        assert!(!spec_auto);
        assert_eq!(hook.take_created_ids().len(), 2);
    }

    #[test]
    fn test_resolve_effective_provider_model_uses_claude_defaults_and_overrides() {
        let mut settings = AppSettings::default();
        settings.agent_engine = "claude".into();
        settings.provider = "claude_code".into();
        settings.claude_model = "opus".into();
        settings.model = "grok-3-mini".into();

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
            claude_model: None,
            antigravity_model: Some("gemini-4-neon-high".into()),
            pi_model: None,
        };

        // Inherits global claude_model when bot has no Claude override
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("claude_code".to_string(), "opus".to_string())
        );

        // Explicit bot.claude_model overrides global claude_model
        bot.claude_model = Some("haiku".into());
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("claude_code".to_string(), "haiku".to_string())
        );

        // Legacy bot.provider == "antigravity" is ignored when global engine is claude
        bot.provider = Some("antigravity".into());
        bot.claude_model = None;
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("claude_code".to_string(), "opus".to_string())
        );

        // Switching global engine to antigravity routes to antigravity ACP & uses antigravity_model
        settings.agent_engine = "antigravity".into();
        settings.antigravity_model = "flash".into();
        bot.provider = Some("claude_code".into());
        bot.antigravity_model = None;
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "flash".to_string())
        );
        bot.antigravity_model = Some("gemini-4-neon-high".into());
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("antigravity".to_string(), "gemini-4-neon-high".to_string())
        );

        // Switching global engine to pi routes to pi RPC & uses pi_model (ignoring stale claude_code/antigravity provider)
        settings.agent_engine = "pi".into();
        settings.pi_model = "openai-codex/gpt-5.4".into();
        bot.provider = Some("claude_code".into());
        bot.pi_model = None;
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("pi".to_string(), "openai-codex/gpt-5.4".to_string())
        );
        bot.pi_model = Some("google/gemini-4-neon".into());
        assert_eq!(
            resolve_effective_provider_model(&bot, &settings),
            ("pi".to_string(), "google/gemini-4-neon".to_string())
        );
    }
}
