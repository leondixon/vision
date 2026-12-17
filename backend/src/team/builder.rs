use crate::acp_manager::{AcpStreamEvent, AcpTurnRequest};
use crate::models::{AgentConfig, ChatMessage};
use crate::routes::AppState;
use crate::team::models::{
    default_persona_avatar, derive_initials, is_valid_persona_avatar, is_valid_persona_runtime,
    PersonaBuilderChatReq, PersonaBuilderChatResp, PersonaBuilderDraft, PersonaBuilderMessage,
    VALID_PERSONA_AVATARS,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

const BUILDER_ACP_TIMEOUT_SECS: u64 = 60;
const MAX_HISTORY_MESSAGES: usize = 20;
const MAX_MESSAGE_CHARS: usize = 4000;

const ALLOWED_ACCENTS: [&str; 8] = [
    "#5e6ad2", "#2584f4", "#14b8a6", "#3fb950", "#f59e0b", "#e5484d", "#ec4899", "#a855f7",
];

#[derive(Debug, Deserialize)]
struct RawBuilderLlmResp {
    reply: String,
    #[serde(default)]
    draft: Option<RawDraftPayload>,
    #[serde(default)]
    suggestions: Vec<String>,
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    create_now: bool,
}

#[derive(Debug, Deserialize, Default)]
struct RawDraftPayload {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    initials: Option<String>,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    system_prompt: Option<String>,
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default)]
    agent_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    schedule_minutes: Option<i64>,
    #[serde(default)]
    sources: Option<Vec<String>>,
    #[serde(default)]
    enabled: Option<bool>,
}

pub async fn handle_builder_chat(
    state: &AppState,
    req: PersonaBuilderChatReq,
) -> Result<PersonaBuilderChatResp, String> {
    let messages: Vec<PersonaBuilderMessage> = req
        .messages
        .into_iter()
        .filter(|m| !m.content.trim().is_empty())
        .map(|mut m| {
            m.role = if m.role.eq_ignore_ascii_case("assistant") {
                "assistant".to_string()
            } else {
                "user".to_string()
            };
            m.content = truncate_chars(m.content.trim(), MAX_MESSAGE_CHARS);
            m
        })
        .collect();

    if messages.is_empty() || !messages.iter().any(|m| m.role == "user") {
        return Err("At least one user message is required".to_string());
    }

    let window: Vec<PersonaBuilderMessage> = if messages.len() > MAX_HISTORY_MESSAGES {
        messages[messages.len() - MAX_HISTORY_MESSAGES..].to_vec()
    } else {
        messages
    };

    let enabled_agents: Vec<AgentConfig> = state
        .agents
        .list()
        .into_iter()
        .filter(|a| a.enabled)
        .collect();

    let existing_draft = req
        .draft
        .map(|d| normalize_draft(d, &enabled_agents));

    let allow_external = !cfg!(test)
        && !env_flag_enabled("CLANKERS_TEAM_DISABLE_LLM");

    if allow_external {
        let system_prompt = build_system_prompt(&enabled_agents);
        let user_prompt = build_user_prompt(&window, existing_draft.as_ref());

        // 1. Direct Gemini / Anthropic API when configured (fast, works on Cloud Brain VM too)
        if let Some(key) = env_non_empty("GEMINI_API_KEY") {
            if let Some(raw) = call_gemini(&key, &system_prompt, &user_prompt).await {
                if let Some(resp) = parse_llm_builder_output(&raw, existing_draft.as_ref(), &enabled_agents, "gemini") {
                    return Ok(resp);
                }
            }
        }
        if let Some(key) = env_non_empty("ANTHROPIC_API_KEY") {
            if let Some(raw) = call_anthropic(&key, &system_prompt, &user_prompt).await {
                if let Some(resp) = parse_llm_builder_output(&raw, existing_draft.as_ref(), &enabled_agents, "anthropic") {
                    return Ok(resp);
                }
            }
        }

        // 2. Local enabled ACP agent (e.g., agy or claude)
        if let Some(agent) = select_builder_acp_agent(&enabled_agents, req.agent_id.as_deref()) {
            let session_id = req
                .session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| Uuid::new_v4().to_string());

            let combined = format!(
                "{system_prompt}\n\nIMPORTANT: Do NOT call any tools, do NOT run shell commands, and do NOT read or edit files. Reply ONLY with the single JSON object.\n\n{user_prompt}"
            );

            if let Some(raw) = call_acp_builder(state, &agent.id, &session_id, &combined).await {
                let provider = format!("acp:{}", agent.id);
                if let Some(resp) = parse_llm_builder_output(&raw, existing_draft.as_ref(), &enabled_agents, &provider) {
                    return Ok(resp);
                }
            }
        }
    }

    // 3. Deterministic conversational fallback (offline / tests / no keys or agents)
    Ok(synthesize_fallback(&window, existing_draft.as_ref(), &enabled_agents))
}

fn select_builder_acp_agent(
    enabled_agents: &[AgentConfig],
    requested: Option<&str>,
) -> Option<AgentConfig> {
    if let Some(req_id) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = enabled_agents.iter().find(|a| a.id == req_id) {
            return Some(found.clone());
        }
    }
    for preferred in ["agy", "claude"] {
        if let Some(found) = enabled_agents.iter().find(|a| a.id == preferred) {
            return Some(found.clone());
        }
    }
    enabled_agents
        .iter()
        .find(|a| a.id != "mock")
        .cloned()
}

fn builder_workspace_dir(state: &AppState) -> PathBuf {
    let dir = state
        .team
        .workspace_dir_for("_persona-builder")
        .unwrap_or_else(|_| env::temp_dir().join("clankers-persona-builder"));
    let _ = fs::create_dir_all(&dir);
    dir
}

async fn call_acp_builder(
    state: &AppState,
    agent_id: &str,
    session_id: &str,
    prompt: &str,
) -> Option<String> {
    let ws_path = builder_workspace_dir(state);
    let chat_id = format!("team-builder:{session_id}");
    let msg = ChatMessage {
        id: format!("bld-{}", Uuid::new_v4()),
        chat_id: chat_id.clone(),
        role: "user".to_string(),
        content: prompt.to_string(),
        model: None,
        attachments: Vec::new(),
        thoughts: Vec::new(),
        tool_calls: Vec::new(),
        plan: Vec::new(),
        context_items: Vec::new(),
        created_at: Utc::now().to_rfc3339(),
    };

    let req = AcpTurnRequest {
        chat_id,
        agent_id: agent_id.to_string(),
        model: None,
        project: None,
        workspace_override: Some(ws_path),
        branch: None,
        history: vec![msg],
        context_block: String::new(),
        settings: state.db.get_settings().unwrap_or_default(),
        attachments_dir: state.db.attachments_dir.clone(),
    };

    let (tx, mut rx) = mpsc::channel::<AcpStreamEvent>(128);
    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();

    let collect_task = tokio::spawn(async move {
        let mut text = String::new();
        let mut err: Option<String> = None;
        while let Some(ev) = rx.recv().await {
            match ev {
                AcpStreamEvent::Delta(chunk) => text.push_str(&chunk),
                AcpStreamEvent::Error(e) => err = Some(e),
                AcpStreamEvent::Thought(_)
                | AcpStreamEvent::ToolCall(_)
                | AcpStreamEvent::Plan(_)
                | AcpStreamEvent::Usage(_) => {}
            }
        }
        (text, err)
    });

    let stream_fut = state.acp_manager.stream_turn(req, tx, cancel_rx);
    let timed = tokio::time::timeout(Duration::from_secs(BUILDER_ACP_TIMEOUT_SECS), stream_fut).await;
    if timed.is_err() {
        let _ = cancel_tx.send(());
        return None;
    }
    if let Ok(Err(_)) = timed {
        return None;
    }

    let (text, err) = collect_task.await.ok()?;
    if err.is_some() || text.trim().is_empty() {
        return None;
    }
    Some(text)
}

async fn call_gemini(api_key: &str, system_prompt: &str, prompt: &str) -> Option<String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let model = env_non_empty("CLANKERS_TEAM_GEMINI_MODEL")
        .unwrap_or_else(|| "gemini-2.5-flash".to_string());
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
        "generationConfig": {
            "temperature": 0.45,
            "maxOutputTokens": 1200,
            "responseMimeType": "application/json"
        }
    });
    let resp = http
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

async fn call_anthropic(api_key: &str, system_prompt: &str, prompt: &str) -> Option<String> {
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let model = env_non_empty("CLANKERS_TEAM_ANTHROPIC_MODEL")
        .unwrap_or_else(|| "claude-haiku-5-5".to_string());
    let body = json!({
        "model": model,
        "max_tokens": 1200,
        "system": system_prompt,
        "messages": [{ "role": "user", "content": prompt }]
    });
    let resp = http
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

fn build_system_prompt(enabled_agents: &[AgentConfig]) -> String {
    let agents_desc = if enabled_agents.is_empty() {
        "none (use runtime \"llm\")".to_string()
    } else {
        enabled_agents
            .iter()
            .filter(|a| a.id != "mock")
            .map(|a| format!("{} ({})", a.id, a.name))
            .collect::<Vec<_>>()
            .join(", ")
    };

    format!(
        r#"You are Clankers' Persona Builder — a sharp, collaborative assistant who helps the user design and refine a new AI teammate (persona) through a short, natural conversation.

Respond ONLY with a single valid JSON object matching this exact schema:
{{
  "reply": "Conversational markdown reply (1-4 concise sentences). Confirm what you shaped/updated, and ask at most 1-2 brief clarifying questions if helpful.",
  "draft": {{
    "name": "Short human or bot name, e.g. 'Ada' or 'Sentinel'",
    "role": "Concise 1-3 word role, e.g. 'PR Reviewer', 'PM', 'Release Ops'",
    "initials": "2-letter initials",
    "accent": "One of: {accents}",
    "avatar": "One of: {avatars}",
    "system_prompt": "Clear, specific, actionable instructions written in second person ('You are ...'). Include what they watch for, how they communicate, and when they should stay silent vs post action cards.",
    "runtime": "One of: 'llm' (lightweight Cloud Brain, no tools), 'acp' (coding agent with tools in its own workspace), 'cursor' (Cursor CLI with Grok)",
    "agent_id": "Required when runtime is 'acp', null otherwise. Available enabled agents: {agents}",
    "model": "Optional model override or null",
    "schedule_minutes": 0,
    "sources": ["linear", "chats"],
    "enabled": true
  }},
  "suggestions": ["2 to 4 short clickable quick-reply options the user might want to pick next"],
  "ready": true,
  "create_now": false
}}

Rules:
1. On the very first user message describing what they want, IMMEDIATELY draft a strong, concrete persona in `draft` (never leave `draft` null once the user states any goal). Then ask 1-2 sharp questions to refine it (e.g., runtime/tools, cadence, tone, or scope).
2. On follow-up messages, preserve every field of the current draft unless the user asked to change it, and weave refinements into `system_prompt` cleanly.
3. Default `runtime` to `"acp"` (with a valid enabled `agent_id`) whenever an enabled ACP agent is available, so the bot can chat conversationally, remember context in `MEMORY.md`, and run `clankers` CLI tools (including `clankers grok-bot`, `clankers linear`, and `clankers chats`). Only use `"llm"` if no ACP agents are available or the user explicitly asks for a lightweight no-tools bot.
4. `schedule_minutes` must be `0` (manual/on-demand) or a positive interval like `15`, `30`, `60`, or `240`.
5. `sources` may only contain `"linear"` and/or `"chats"`.
6. Set `ready: true` whenever `draft` has a solid `name`, `role`, and `system_prompt`.
7. Set `create_now: true` ONLY when the user explicitly confirms they want to create/save/add the persona right now (e.g. "create it", "looks good, go ahead", "add them to my team") AND `ready` is true.
8. Include `"Create this persona"` as one of `suggestions` whenever `ready` is true and `create_now` is false."#,
        accents = ALLOWED_ACCENTS.join(", "),
        avatars = VALID_PERSONA_AVATARS.join(", "),
        agents = agents_desc,
    )
}

fn build_user_prompt(
    messages: &[PersonaBuilderMessage],
    existing_draft: Option<&PersonaBuilderDraft>,
) -> String {
    let mut parts = Vec::new();
    if let Some(draft) = existing_draft {
        if let Ok(json) = serde_json::to_string_pretty(draft) {
            parts.push(format!("Current persona draft:\n```json\n{json}\n```"));
        }
    } else {
        parts.push("Current persona draft: none yet.".to_string());
    }

    let transcript = messages
        .iter()
        .map(|m| {
            let speaker = if m.role == "assistant" { "Builder" } else { "User" };
            format!("{speaker}: {}", m.content)
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    parts.push(format!("Conversation so far:\n{transcript}"));
    parts.push("Respond with the single JSON object now.".to_string());
    parts.join("\n\n")
}

fn extract_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let stripped = if let Some(rest) = trimmed.strip_prefix("```") {
        let after_lang = rest.split_once('\n').map(|(_, body)| body).unwrap_or(rest);
        after_lang
            .trim()
            .strip_suffix("```")
            .unwrap_or(after_lang)
            .trim()
    } else {
        trimmed
    };
    if stripped.starts_with('{') && stripped.ends_with('}') {
        return Some(stripped);
    }
    let start = stripped.find('{')?;
    let end = stripped.rfind('}')?;
    (end > start).then(|| &stripped[start..=end])
}

pub fn parse_llm_builder_output(
    raw: &str,
    existing_draft: Option<&PersonaBuilderDraft>,
    enabled_agents: &[AgentConfig],
    provider: &str,
) -> Option<PersonaBuilderChatResp> {
    let json_slice = extract_json_object(raw)?;
    let parsed: RawBuilderLlmResp = serde_json::from_str(json_slice).ok()?;
    let reply = parsed.reply.trim().to_string();
    if reply.is_empty() {
        return None;
    }

    let merged_draft = parsed.draft.map(|raw_draft| {
        let base = existing_draft.cloned().unwrap_or_default();
        let next_name = non_empty_or(raw_draft.name, base.name.clone());
        let name_changed = !next_name.eq_ignore_ascii_case(&base.name);
        let next_initials = match raw_draft.initials {
            Some(i) if !i.trim().is_empty() => Some(i),
            _ if name_changed => None,
            _ => base.initials,
        };
        let merged = PersonaBuilderDraft {
            name: next_name,
            role: non_empty_or(raw_draft.role, base.role),
            initials: next_initials,
            accent: raw_draft.accent.or(base.accent),
            avatar: raw_draft.avatar.or(base.avatar),
            system_prompt: non_empty_or(raw_draft.system_prompt, base.system_prompt),
            runtime: non_empty_or(raw_draft.runtime, base.runtime),
            agent_id: raw_draft.agent_id.or(base.agent_id),
            model: raw_draft.model.or(base.model),
            schedule_minutes: raw_draft.schedule_minutes.unwrap_or(base.schedule_minutes),
            sources: raw_draft.sources.unwrap_or(base.sources),
            enabled: raw_draft.enabled.unwrap_or(base.enabled),
        };
        normalize_draft(merged, enabled_agents)
    });

    let draft_complete = merged_draft.as_ref().is_some_and(is_draft_complete);
    let ready = parsed.ready && draft_complete || draft_complete;
    let create_now = parsed.create_now && draft_complete;

    let suggestions: Vec<String> = parsed
        .suggestions
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(4)
        .collect();

    Some(PersonaBuilderChatResp {
        reply,
        draft: merged_draft,
        suggestions,
        ready,
        create_now,
        provider: provider.to_string(),
    })
}

fn non_empty_or(opt: Option<String>, fallback: String) -> String {
    opt.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

fn is_draft_complete(d: &PersonaBuilderDraft) -> bool {
    !d.name.trim().is_empty()
        && !d.role.trim().is_empty()
        && !d.system_prompt.trim().is_empty()
}

pub fn normalize_draft(
    mut draft: PersonaBuilderDraft,
    enabled_agents: &[AgentConfig],
) -> PersonaBuilderDraft {
    draft.name = draft.name.trim().to_string();
    draft.role = draft.role.trim().to_string();
    draft.system_prompt = draft.system_prompt.trim().to_string();
    draft.schedule_minutes = draft.schedule_minutes.max(0);

    let norm_runtime = draft.runtime.trim().to_ascii_lowercase();
    draft.runtime = if is_valid_persona_runtime(&norm_runtime) {
        norm_runtime
    } else {
        "llm".to_string()
    };

    if draft.runtime == "acp" {
        let valid_requested = draft
            .agent_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .filter(|id| enabled_agents.iter().any(|a| a.id == *id))
            .map(str::to_string);
        if let Some(aid) = valid_requested {
            draft.agent_id = Some(aid);
        } else if let Some(default_agent) = select_builder_acp_agent(enabled_agents, None)
            .or_else(|| enabled_agents.first().cloned())
        {
            draft.agent_id = Some(default_agent.id);
        } else {
            draft.runtime = "llm".to_string();
            draft.agent_id = None;
        }
    } else {
        draft.agent_id = None;
    }

    draft.model = draft
        .model
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if draft.runtime == "llm" {
        draft.model = None;
    }

    let initials = draft
        .initials
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(3).collect::<String>().to_uppercase())
        .unwrap_or_else(|| {
            if draft.name.is_empty() {
                "AI".to_string()
            } else {
                derive_initials(&draft.name)
            }
        });
    draft.initials = Some(initials);

    let accent = draft
        .accent
        .as_deref()
        .map(str::trim)
        .filter(|s| s.starts_with('#') && (s.len() == 7 || s.len() == 4))
        .map(str::to_string)
        .unwrap_or_else(|| "#5e6ad2".to_string());
    draft.accent = Some(accent);

    let avatar = draft
        .avatar
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| is_valid_persona_avatar(s))
        .unwrap_or_else(|| {
            let seed = if !draft.name.is_empty() {
                draft.name.as_str()
            } else if !draft.role.is_empty() {
                draft.role.as_str()
            } else {
                "persona"
            };
            default_persona_avatar(seed).to_string()
        });
    draft.avatar = Some(avatar);

    let mut clean_sources = Vec::new();
    for src in draft.sources {
        let norm = src.trim().to_ascii_lowercase();
        if matches!(norm.as_str(), "linear" | "chats") && !clean_sources.contains(&norm) {
            clean_sources.push(norm);
        }
    }
    if clean_sources.is_empty() {
        clean_sources = vec!["linear".to_string(), "chats".to_string()];
    }
    draft.sources = clean_sources;

    draft
}

/// Smart deterministic fallback used when no LLM keys/ACP agents are available (or in unit tests).
pub fn synthesize_fallback(
    messages: &[PersonaBuilderMessage],
    existing_draft: Option<&PersonaBuilderDraft>,
    enabled_agents: &[AgentConfig],
) -> PersonaBuilderChatResp {
    let last_user = messages
        .iter()
        .rev()
        .find(|m| m.role == "user")
        .map(|m| m.content.trim())
        .unwrap_or("");
    let lower = last_user.to_ascii_lowercase();

    let mut draft = existing_draft.cloned().unwrap_or_default();
    let is_first_draft = !is_draft_complete(&draft);
    let mut changes: Vec<String> = Vec::new();

    if is_first_draft {
        // Infer archetype & defaults from the initial description
        let (default_name, default_role, default_avatar, default_accent, default_sched, focus) =
            if lower.contains("review") || lower.contains("pr") || lower.contains("code") || lower.contains("arch") {
                (
                    "Vex",
                    "Code Reviewer",
                    "vanguard",
                    "#3fb950",
                    60,
                    "Review recent engineering chats, diffs, and pull requests for bugs, reliability edge cases, and architectural risks. Propose crisp, actionable follow-ups.",
                )
            } else if lower.contains("qa") || lower.contains("test") || lower.contains("a11y") || lower.contains("accessib") || lower.contains("bug") {
                (
                    "Kira",
                    "QA Engineer",
                    "sentinel",
                    "#f59e0b",
                    0,
                    "Watch for regressions, missing test coverage, keyboard/accessibility gaps, and flaky flows across recent work. Surface focused QA checks ready to run.",
                )
            } else if lower.contains("linear") || lower.contains("pm") || lower.contains("triage") || lower.contains("roadmap") || lower.contains("product") {
                (
                    "Lina",
                    "PM",
                    "envoy",
                    "#5e6ad2",
                    30,
                    "Scan Linear issues and recent chat outcomes to surface high-leverage, unblocked, well-scoped tasks ready to tackle next.",
                )
            } else if lower.contains("deploy") || lower.contains("ci") || lower.contains("ops") || lower.contains("release") || lower.contains("incident") {
                (
                    "Orin",
                    "Release Ops",
                    "forge",
                    "#14b8a6",
                    15,
                    "Monitor deployments, CI failures, and release blockers. Stay quiet when healthy; alert immediately with concrete recovery steps when something breaks.",
                )
            } else if lower.contains("sec") || lower.contains("auth") || lower.contains("vuln") {
                (
                    "Nyx",
                    "Security",
                    "spectre",
                    "#e5484d",
                    60,
                    "Audit recent changes and open tasks for auth boundary gaps, input validation issues, and secret handling risks.",
                )
            } else {
                (
                    "Nova",
                    "Teammate",
                    "nova",
                    "#2584f4",
                    30,
                    "Help keep work moving by surfacing concrete next actions, risks, and follow-ups based on connected sources.",
                )
            };

        draft.name = default_name.to_string();
        draft.role = default_role.to_string();
        draft.avatar = Some(default_avatar.to_string());
        draft.accent = Some(default_accent.to_string());
        draft.schedule_minutes = default_sched;
        draft.sources = vec!["linear".to_string(), "chats".to_string()];
        if let Some(agent) = select_builder_acp_agent(enabled_agents, None) {
            draft.runtime = "acp".to_string();
            draft.agent_id = Some(agent.id);
        } else {
            draft.runtime = "llm".to_string();
            draft.agent_id = None;
        }
        draft.enabled = true;
        draft.system_prompt = format!(
            "You are {} ({}), a dedicated teammate on the user's Personal AI Team. {} User goal: {}",
            draft.name, draft.role, focus, last_user
        );
    }

    // Apply explicit refinements from the latest user message
    if let Some(new_name) = extract_requested_name(last_user) {
        if !new_name.eq_ignore_ascii_case(&draft.name) {
            draft.name = new_name;
            draft.initials = None;
            changes.push(format!("renamed to **{}**", draft.name));
        }
    }

    if let Some(minutes) = extract_requested_schedule(&lower) {
        draft.schedule_minutes = minutes;
        let label = if minutes == 0 {
            "manual only".to_string()
        } else if minutes % 60 == 0 {
            format!("every {}h", minutes / 60)
        } else {
            format!("every {minutes}m")
        };
        changes.push(format!("set cadence to **{label}**"));
    }

    if lower.contains("cursor") || lower.contains("grok") {
        draft.runtime = "cursor".to_string();
        draft.agent_id = None;
        draft.model = Some("grok".to_string());
        changes.push("switched runtime to **Cursor (Grok)**".to_string());
    } else if lower.contains("claude") || lower.contains("acp") || lower.contains("coding agent") || lower.contains("with tools") {
        if let Some(agent) = enabled_agents
            .iter()
            .find(|a| lower.contains(&a.id.to_ascii_lowercase()))
            .cloned()
            .or_else(|| select_builder_acp_agent(enabled_agents, None))
            .or_else(|| enabled_agents.first().cloned())
        {
            draft.runtime = "acp".to_string();
            draft.agent_id = Some(agent.id.clone());
            changes.push(format!("switched runtime to **{} (ACP)**", agent.name));
        }
    } else if lower.contains("llm") || lower.contains("cloud brain") || lower.contains("lightweight") {
        draft.runtime = "llm".to_string();
        draft.agent_id = None;
        draft.model = None;
        changes.push("set runtime to **LLM / Cloud Brain**".to_string());
    }

    if lower.contains("linear only") || (lower.contains("only linear") && !lower.contains("chat")) {
        draft.sources = vec!["linear".to_string()];
        changes.push("limited sources to **Linear**".to_string());
    } else if lower.contains("chats only") || lower.contains("only chats") {
        draft.sources = vec!["chats".to_string()];
        changes.push("limited sources to **Chats**".to_string());
    }

    // Check if user wants to create now
    let wants_create = !is_first_draft && is_create_confirmation(&lower);

    if !is_first_draft && !wants_create && changes.is_empty() && !last_user.is_empty() {
        // Incorporate general instruction refinement into system prompt
        if !draft.system_prompt.contains(last_user) {
            draft.system_prompt = format!(
                "{}\n\nAdditional guidance: {}",
                draft.system_prompt.trim(),
                last_user
            );
            changes.push("updated the system instructions".to_string());
        }
    }

    let draft = normalize_draft(draft, enabled_agents);

    let reply = if wants_create {
        format!(
            "Creating **{}** ({}) now and adding them to your team!",
            draft.name, draft.role
        )
    } else if is_first_draft {
        format!(
            "Here's a first draft for **{}** ({}). Tell me if you want to rename them, change how often they check in, switch them to a tool-using coding agent, or refine their instructions — or create them right away.",
            draft.name, draft.role
        )
    } else if !changes.is_empty() {
        format!(
            "Updated **{}**: {}. Want to tweak anything else, or shall I create this persona?",
            draft.name,
            changes.join(", ")
        )
    } else {
        format!(
            "**{}** ({}) looks ready. Let me know any final tweaks or click **Create Persona** whenever you're ready.",
            draft.name, draft.role
        )
    };

    let mut suggestions = Vec::new();
    if !wants_create {
        if draft.schedule_minutes == 0 {
            suggestions.push("Check in every 30m".to_string());
        } else {
            suggestions.push("Make it manual only".to_string());
        }
        if draft.runtime == "llm" && !enabled_agents.is_empty() {
            suggestions.push("Give them coding agent tools".to_string());
        } else if draft.runtime != "llm" {
            suggestions.push("Use lightweight Cloud Brain".to_string());
        }
        suggestions.push("Be stricter and more concise".to_string());
        suggestions.push("Create this persona".to_string());
    }

    PersonaBuilderChatResp {
        reply,
        ready: is_draft_complete(&draft),
        create_now: wants_create,
        draft: Some(draft),
        suggestions,
        provider: "fallback".to_string(),
    }
}

fn is_create_confirmation(lower: &str) -> bool {
    let trimmed = lower.trim();
    let exact = [
        "create",
        "create it",
        "create them",
        "create this persona",
        "create persona",
        "looks good",
        "ship it",
        "go ahead",
        "yes",
        "yes create it",
        "save it",
        "add them",
    ];
    if exact.contains(&trimmed) {
        return true;
    }
    trimmed.contains("create this persona")
        || trimmed.contains("create it")
        || trimmed.contains("create them")
        || trimmed.contains("add to my team")
        || trimmed.contains("add them to")
        || (trimmed.starts_with("looks good") && trimmed.len() < 40)
}

fn extract_requested_name(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let stop_words = ["and", "with", "who", "to", "for", "that", "every", "on", "in", "using", "as"];
    for prefix in ["call them ", "call it ", "call her ", "call him ", "name them ", "name it ", "rename to ", "rename them to "] {
        if let Some(idx) = lower.find(prefix) {
            let after = &text[idx + prefix.len()..];
            let candidate: String = after
                .trim()
                .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'))
                .split(|c: char| matches!(c, ',' | '.' | ';' | '\n'))
                .next()
                .unwrap_or("")
                .split_whitespace()
                .take_while(|w| {
                    let lw = w.trim_matches(|c: char| !c.is_alphanumeric()).to_ascii_lowercase();
                    !stop_words.contains(&lw.as_str())
                })
                .take(2)
                .collect::<Vec<_>>()
                .join(" ");
            let clean = candidate.trim_matches(|c: char| !c.is_alphanumeric() && c != '-' && c != ' ');
            if !clean.is_empty() && clean.len() <= 32 {
                return Some(clean.to_string());
            }
        }
    }
    None
}

fn extract_requested_schedule(lower: &str) -> Option<i64> {
    if lower.contains("manual only") || lower.contains("on demand") || lower.contains("no schedule") {
        return Some(0);
    }
    if lower.contains("every 15") || lower.contains("15m") || lower.contains("15 min") {
        return Some(15);
    }
    if lower.contains("every 30") || lower.contains("30m") || lower.contains("30 min") || lower.contains("half hour") {
        return Some(30);
    }
    if lower.contains("every 4h") || lower.contains("4 hours") || lower.contains("every 4 hours") {
        return Some(240);
    }
    if lower.contains("every 1h") || lower.contains("every hour") || lower.contains("hourly") {
        return Some(60);
    }
    None
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_flag_enabled(name: &str) -> bool {
    env::var(name)
        .ok()
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn truncate_chars(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        chars[..max].iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn sample_agent(id: &str, name: &str) -> AgentConfig {
        AgentConfig {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            transport: "acp".into(),
            command: id.into(),
            args: vec![],
            env: HashMap::new(),
            default_model: String::new(),
            enabled: true,
            builtin: true,
        }
    }

    #[test]
    fn test_fallback_creates_refines_and_confirms_draft() {
        let agents = vec![sample_agent("claude", "Claude Code")];

        // Turn 1: initial description produces a complete draft
        let r1 = synthesize_fallback(
            &[PersonaBuilderMessage {
                role: "user".into(),
                content: "I want a strict PR reviewer who watches for bugs".into(),
            }],
            None,
            &agents,
        );
        assert!(r1.ready);
        assert!(!r1.create_now);
        let d1 = r1.draft.expect("expected initial draft");
        assert_eq!(d1.role, "Code Reviewer");
        assert!(!d1.system_prompt.is_empty());

        // Turn 2: refine name, schedule, and runtime
        let r2 = synthesize_fallback(
            &[
                PersonaBuilderMessage {
                    role: "user".into(),
                    content: "I want a strict PR reviewer".into(),
                },
                PersonaBuilderMessage {
                    role: "assistant".into(),
                    content: r1.reply.clone(),
                },
                PersonaBuilderMessage {
                    role: "user".into(),
                    content: "Call them Ada, check every 30m, and use claude".into(),
                },
            ],
            Some(&d1),
            &agents,
        );
        assert!(r2.ready);
        assert!(!r2.create_now);
        let d2 = r2.draft.expect("expected refined draft");
        assert_eq!(d2.name, "Ada");
        assert_eq!(d2.initials.as_deref(), Some("AD"));
        assert_eq!(d2.schedule_minutes, 30);
        assert_eq!(d2.runtime, "acp");
        assert_eq!(d2.agent_id.as_deref(), Some("claude"));

        // Turn 3: confirm creation in chat
        let r3 = synthesize_fallback(
            &[PersonaBuilderMessage {
                role: "user".into(),
                content: "Create this persona".into(),
            }],
            Some(&d2),
            &agents,
        );
        assert!(r3.ready);
        assert!(r3.create_now);
        assert_eq!(r3.draft.unwrap().name, "Ada");
    }

    #[test]
    fn test_parse_llm_builder_output_extracts_fenced_json_and_normalizes() {
        let agents = vec![sample_agent("agy", "Antigravity")];
        let raw = r#"Here you go:
```json
{
  "reply": "Drafted **Scout** for your Linear triage.",
  "draft": {
    "name": "Scout",
    "role": "Triage PM",
    "avatar": "invalid-avatar",
    "runtime": "acp",
    "agent_id": "nonexistent",
    "system_prompt": "You are Scout, triage Linear issues.",
    "schedule_minutes": -10,
    "sources": ["linear", "bogus"]
  },
  "suggestions": ["Check every 30m", "Create this persona"],
  "ready": true,
  "create_now": false
}
```"#;
        let parsed = parse_llm_builder_output(raw, None, &agents, "gemini").unwrap();
        let d = parsed.draft.unwrap();
        assert_eq!(d.name, "Scout");
        assert_eq!(d.runtime, "acp");
        assert_eq!(d.agent_id.as_deref(), Some("agy")); // auto-corrected to enabled agent
        assert_eq!(d.schedule_minutes, 0);
        assert_eq!(d.sources, vec!["linear".to_string()]);
        assert!(is_valid_persona_avatar(d.avatar.as_deref().unwrap()));
        assert!(parsed.ready);
        assert!(!parsed.create_now);
    }
}
