use crate::models::AgentConfig;
use crate::team::models::TeamPersonaRecord;
use serde::Deserialize;
#[cfg(not(test))]
use serde_json::json;
use std::collections::HashSet;
#[cfg(not(test))]
use std::env;
#[cfg(not(test))]
use std::time::Duration;

#[cfg(not(test))]
const LLM_CLASSIFIER_TIMEOUT: Duration = Duration::from_secs(4);
#[cfg(not(test))]
const MAX_CLASSIFIER_EVENT_CHARS: usize = 1200;
const MAX_REASON_CHARS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnIntent {
    QuickChat,
    ToolAction,
    DeepReasoning,
    DelegateWork,
}

impl TurnIntent {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::QuickChat => "quick_chat",
            Self::ToolAction => "tool_action",
            Self::DeepReasoning => "deep_reasoning",
            Self::DelegateWork => "delegate_work",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "quick_chat" => Some(Self::QuickChat),
            "tool_action" => Some(Self::ToolAction),
            "deep_reasoning" => Some(Self::DeepReasoning),
            "delegate_work" => Some(Self::DelegateWork),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    pub intent: String,
    pub agent_id: Option<String>,
    pub model: Option<String>,
    pub reason: String,
    pub source: String, // "heuristic" | "llm" | "pinned"
}

fn cap_reason(reason: &str) -> String {
    let trimmed = reason.trim();
    if trimmed.chars().count() <= MAX_REASON_CHARS {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(MAX_REASON_CHARS - 1).collect();
        out.push('…');
        out
    }
}

#[cfg(not(test))]
fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(not(test))]
fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(not(test))]
fn env_flag_enabled(name: &str) -> bool {
    matches!(
        env::var(name)
            .ok()
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Returns true if `term` appears in `lower_haystack` on Unicode alphanumeric word boundaries.
fn contains_term(lower_haystack: &str, term: &str) -> bool {
    if term.is_empty() || term.len() > lower_haystack.len() {
        return false;
    }
    let mut offset = 0;
    while let Some(rel) = lower_haystack[offset..].find(term) {
        let idx = offset + rel;
        let end = idx + term.len();
        let left_ok = lower_haystack[..idx]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        let right_ok = lower_haystack[end..]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        if left_ok && right_ok {
            return true;
        }
        let step = lower_haystack[idx..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        offset = idx + step;
    }
    false
}

fn contains_any_term(lower_haystack: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| contains_term(lower_haystack, t))
}

/// Strips leading `@mentions` (e.g. `@roger`, `@pm,`) and surrounding whitespace/punctuation
/// for greeting/casualness checks.
fn strip_leading_mentions(text: &str) -> &str {
    let mut rest = text.trim();
    loop {
        if let Some(after_at) = rest.strip_prefix('@') {
            let end = after_at
                .find(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
                .unwrap_or(after_at.len());
            if end == 0 {
                break;
            }
            rest = after_at[end..].trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ':' | ';' | '-' | '!')
            });
        } else {
            break;
        }
    }
    rest.trim()
}

fn normalize_for_greeting(text: &str) -> String {
    let stripped = strip_leading_mentions(text).to_lowercase();
    let cleaned: String = stripped
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

const PURE_GREETINGS: &[&str] = &[
    "hi",
    "hi there",
    "hey",
    "hey there",
    "hello",
    "hello there",
    "yo",
    "sup",
    "hola",
    "howdy",
    "good morning",
    "morning",
    "good afternoon",
    "good evening",
    "gm",
    "gn",
    "thanks",
    "thank you",
    "thanks a lot",
    "thanks so much",
    "thx",
    "ty",
    "tysm",
    "cheers",
    "appreciate it",
    "ok",
    "okay",
    "k",
    "kk",
    "cool",
    "nice",
    "awesome",
    "great",
    "got it",
    "sounds good",
    "makes sense",
    "sgtm",
    "lgtm",
    "np",
    "no problem",
    "you're welcome",
    "youre welcome",
    "ping",
    "pong",
    "how are you",
    "how are you doing",
    "how's it going",
    "hows it going",
    "how is it going",
    "what are you up to",
    "what's up",
    "whats up",
    "wassup",
    "you there",
    "are you there",
    "who are you",
    "what can you do",
    "bye",
    "goodbye",
    "see ya",
    "see you",
    "later",
];

fn is_pure_greeting_or_ack(event: &str) -> bool {
    let norm = normalize_for_greeting(event);
    if norm.is_empty() {
        return true;
    }
    PURE_GREETINGS.contains(&norm.as_str())
}

const DEEP_UI_DESIGN_TERMS: &[&str] = &[
    "ui",
    "ux",
    "ui/ux",
    "design",
    "redesign",
    "styling",
    "style",
    "styles",
    "layout",
    "layouts",
    "typography",
    "wireframe",
    "mockup",
    "figma",
    "aesthetic",
    "visual hierarchy",
    "accessibility",
    "a11y",
    "responsive",
];

const DEEP_ARCH_SPEC_TERMS: &[&str] = &[
    "architecture",
    "architectural",
    "spec",
    "specs",
    "specification",
    "rfc",
    "rfcs",
    "design-doc",
    "design doc",
    "design docs",
    "system design",
    "technical design",
    "data model",
    "schema design",
    "adr",
];

const DEEP_TRADEOFF_PLANNING_TERMS: &[&str] = &[
    "trade-off",
    "trade-offs",
    "tradeoff",
    "tradeoffs",
    "pros and cons",
    "compare options",
    "complex planning",
    "migration plan",
    "rollout plan",
    "implementation plan",
    "architecture plan",
    "strategic plan",
    "deep dive",
];

const DEEP_ROOT_CAUSE_TERMS: &[&str] = &[
    "root-cause",
    "root cause",
    "race-condition",
    "race condition",
    "race conditions",
    "concurrency",
    "concurrent",
    "deadlock",
    "deadlocks",
    "memory leak",
    "heisenbug",
    "postmortem",
    "post-mortem",
];

const DEEP_SECURITY_TERMS: &[&str] = &[
    "security audit",
    "security review",
    "threat model",
    "vulnerability",
    "vulnerabilities",
    "pentest",
    "penetration test",
    "auth bypass",
    "xss",
    "csrf",
    "sql injection",
];

const DELEGATE_WORK_TERMS: &[&str] = &[
    "fix",
    "implement",
    "refactor",
    "write test",
    "write tests",
    "add test",
    "add tests",
    "unit test",
    "unit tests",
    "add feature",
    "new feature",
    "create pr",
    "create a pr",
    "open pr",
    "open a pr",
    "pull request",
    "worktree",
    "bot inbox",
    "ship",
    "ship it",
    "migrate",
    "migration",
    "hotfix",
    "scaffold",
    "code change",
    "coding task",
];

const TOOL_ACTION_TERMS: &[&str] = &[
    "grokbot",
    "grok bot",
    "grok-bot",
    "grok_bot",
    "grok_bot_response",
    "product manager",
    "pm",
    "qa",
    "linear",
    "slack",
    "ticket",
    "tickets",
    "issue",
    "issues",
    "status",
    "check",
    "scan",
    "search",
    "lookup",
    "look up",
    "notify",
    "ask",
    "say hi to",
    "say hello to",
    "tell",
    "message",
    "triage",
    "digest",
    "standup",
    "remind",
    "follow up",
    "sync with",
];

fn is_build_status_query(lower: &str) -> bool {
    contains_term(lower, "build status")
        || (contains_term(lower, "the build")
            && contains_any_term(lower, &["status", "check", "passing", "green", "red", "failed"]))
}

fn matches_delegate_work(lower: &str) -> bool {
    if contains_any_term(lower, DELEGATE_WORK_TERMS) {
        return true;
    }
    contains_term(lower, "build") && !is_build_status_query(lower)
}

/// Fast, deterministic, zero-network intent classification.
pub fn classify_heuristic(event: &str, trigger_source: &str) -> (TurnIntent, String) {
    let source = trigger_source.trim().to_ascii_lowercase();
    let trimmed = event.trim();
    let lower = trimmed.to_lowercase();

    // 1. Scheduled / manual / chat-completion triggers always need tool-capable execution.
    match source.as_str() {
        "schedule" => {
            return (
                TurnIntent::ToolAction,
                cap_reason("Scheduled check-in — routing to tool-capable model"),
            );
        }
        "manual" => {
            return (
                TurnIntent::ToolAction,
                cap_reason("Manual check-in run — routing to tool-capable model"),
            );
        }
        "chat_completed" | "chat.completed" => {
            return (
                TurnIntent::ToolAction,
                cap_reason("Chat completion event — routing to tool-capable model"),
            );
        }
        _ => {}
    }

    let is_user = source.is_empty() || source == "user";
    let is_user_or_grok =
        is_user || source.starts_with("grok-bot:") || source.starts_with("grok_bot:");

    // 2. Pure greetings / pleasantries / acks -> QuickChat (for user messages).
    if is_user && is_pure_greeting_or_ack(trimmed) {
        return (
            TurnIntent::QuickChat,
            cap_reason("Quick conversational greeting or acknowledgement"),
        );
    }

    // 3. DeepReasoning: UI/UX/design, architecture/spec/RFC, trade-offs, root-cause/concurrency, security audit.
    if contains_any_term(&lower, DEEP_UI_DESIGN_TERMS) {
        return (
            TurnIntent::DeepReasoning,
            cap_reason("UI/UX or design task — routing to deep reasoning model"),
        );
    }
    if contains_any_term(&lower, DEEP_ARCH_SPEC_TERMS) {
        return (
            TurnIntent::DeepReasoning,
            cap_reason("Architecture or spec task — routing to deep reasoning model"),
        );
    }
    if contains_any_term(&lower, DEEP_ROOT_CAUSE_TERMS) {
        return (
            TurnIntent::DeepReasoning,
            cap_reason("Root-cause or concurrency debugging — routing to deep reasoning"),
        );
    }
    if contains_any_term(&lower, DEEP_SECURITY_TERMS) {
        return (
            TurnIntent::DeepReasoning,
            cap_reason("Security audit or review — routing to deep reasoning model"),
        );
    }
    if contains_any_term(&lower, DEEP_TRADEOFF_PLANNING_TERMS) {
        return (
            TurnIntent::DeepReasoning,
            cap_reason("Trade-off or complex planning — routing to deep reasoning"),
        );
    }

    // 4. DelegateWork: explicit coding/repo work requests from user or grok-bot callbacks.
    if is_user_or_grok && matches_delegate_work(&lower) {
        return (
            TurnIntent::DelegateWork,
            cap_reason("Coding or repo task — routing for worktree delegation"),
        );
    }

    // 5. ToolAction: integration, lookup, status, or liaison tasks.
    if contains_any_term(&lower, TOOL_ACTION_TERMS) {
        return (
            TurnIntent::ToolAction,
            cap_reason("Integration, lookup, or liaison request"),
        );
    }

    // 6. Very short casual non-actionable user messages (< 60 chars, no keywords above).
    let stripped = strip_leading_mentions(trimmed);
    if is_user && stripped.chars().count() < 60 {
        return (
            TurnIntent::QuickChat,
            cap_reason("Short casual message with no tool or coding keywords"),
        );
    }

    // 7. Longer non-keyword messages or automated triggers default to ToolAction.
    (
        TurnIntent::ToolAction,
        cap_reason("General actionable request — enabling tool-capable model"),
    )
}

#[derive(Debug, Deserialize)]
struct RawLlmClassification {
    intent: String,
    #[serde(default)]
    reason: String,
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

fn parse_llm_classification(raw: &str) -> Option<(TurnIntent, String)> {
    let json_slice = extract_json_object(raw)?;
    let parsed: RawLlmClassification = serde_json::from_str(json_slice).ok()?;
    let intent = TurnIntent::from_str_opt(&parsed.intent)?;
    let reason = if parsed.reason.trim().is_empty() {
        match intent {
            TurnIntent::QuickChat => "Classified as quick chat".to_string(),
            TurnIntent::ToolAction => "Classified as tool action".to_string(),
            TurnIntent::DeepReasoning => "Classified as deep reasoning".to_string(),
            TurnIntent::DelegateWork => "Classified as coding delegation".to_string(),
        }
    } else {
        cap_reason(&parsed.reason)
    };
    Some((intent, reason))
}

#[cfg(not(test))]
fn build_classifier_prompts(event: &str, trigger_source: &str, persona_role: &str) -> (String, String) {
    let system_prompt = r#"You classify incoming messages for a personal AI teammate router into one of four intents.
Respond ONLY with a single JSON object: {"intent": "<intent>", "reason": "<concise reason <= 75 chars>"}.

Valid intents:
- "quick_chat": casual conversation, greetings, pleasantries, quick personal questions needing no tools or deep analysis.
- "tool_action": lookups, status checks, Linear/Slack/GrokBot liaison, messaging other bots, or scheduled check-ins.
- "deep_reasoning": UI/UX/design/styling/layout, architecture/specs/RFCs, trade-off analysis, root-cause/concurrency debugging, security audits, or complex planning.
- "delegate_work": explicit repo/coding implementation requests (fix, implement, build, refactor, write tests, open PR, worktree, migrate, ship)."#
        .to_string();

    let clipped_event = truncate_chars(event.trim(), MAX_CLASSIFIER_EVENT_CHARS);
    let user_prompt = format!(
        "persona_role: {}\ntrigger_source: {}\nmessage:\n{}",
        persona_role.trim(),
        trigger_source.trim(),
        clipped_event
    );
    (system_prompt, user_prompt)
}

#[cfg(not(test))]
async fn call_gemini_classifier(
    http: &reqwest::Client,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Option<String> {
    let model = env_non_empty("CLANKERS_TEAM_ROUTER_GEMINI_MODEL")
        .unwrap_or_else(|| "gemini-2.5-flash".to_string());
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": [{ "role": "user", "parts": [{ "text": user_prompt }] }],
        "generationConfig": {
            "temperature": 0.0,
            "maxOutputTokens": 128,
            "responseMimeType": "application/json"
        }
    });
    let resp = http
        .post(&url)
        .timeout(LLM_CLASSIFIER_TIMEOUT)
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

#[cfg(not(test))]
async fn call_anthropic_classifier(
    http: &reqwest::Client,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Option<String> {
    let model = env_non_empty("CLANKERS_TEAM_ROUTER_ANTHROPIC_MODEL")
        .unwrap_or_else(|| "claude-haiku-5-5".to_string());
    let body = json!({
        "model": model,
        "max_tokens": 128,
        "temperature": 0.0,
        "system": system_prompt,
        "messages": [{ "role": "user", "content": user_prompt }]
    });
    let resp = http
        .post("https://api.anthropic.com/v1/messages")
        .timeout(LLM_CLASSIFIER_TIMEOUT)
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

/// Optional fast LLM intent classifier (Gemini 2.5 Flash or Claude Haiku 5.5, strict 4s timeout).
/// Disabled in `#[cfg(test)]` and returns `None` on any error, timeout, or missing API key.
pub async fn classify_with_llm(
    http: &reqwest::Client,
    event: &str,
    trigger_source: &str,
    persona_role: &str,
) -> Option<(TurnIntent, String)> {
    #[cfg(test)]
    {
        let _ = (http, event, trigger_source, persona_role);
        return None;
    }

    #[cfg(not(test))]
    {
        if env_flag_enabled("CLANKERS_TEAM_DISABLE_LLM") {
            return None;
        }
        let (system_prompt, user_prompt) =
            build_classifier_prompts(event, trigger_source, persona_role);

        tokio::time::timeout(LLM_CLASSIFIER_TIMEOUT, async {
            if let Some(api_key) = env_non_empty("GEMINI_API_KEY") {
                if let Some(raw) =
                    call_gemini_classifier(http, &api_key, &system_prompt, &user_prompt).await
                {
                    if let Some(parsed) = parse_llm_classification(&raw) {
                        return Some(parsed);
                    }
                }
            }

            if let Some(api_key) = env_non_empty("ANTHROPIC_API_KEY") {
                if let Some(raw) =
                    call_anthropic_classifier(http, &api_key, &system_prompt, &user_prompt).await
                {
                    if let Some(parsed) = parse_llm_classification(&raw) {
                        return Some(parsed);
                    }
                }
            }

            None
        })
        .await
        .ok()
        .flatten()
    }
}

fn non_empty_owned(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// Selects the optimal `(agent_id, model)` pair for a classified `TurnIntent`.
pub fn select_agent_and_model(
    intent: TurnIntent,
    persona: &TeamPersonaRecord,
    enabled_agents: &[AgentConfig],
) -> (Option<String>, Option<String>) {
    if persona.runtime.trim().eq_ignore_ascii_case("cursor") {
        let model = non_empty_owned(persona.model.as_deref())
            .or_else(|| Some("grok".to_string()));
        return (Some("cursor".to_string()), model);
    }

    if persona.agent_id.as_deref() == Some("mock") {
        return (persona.agent_id.clone(), persona.model.clone());
    }

    let real_agents: Vec<&AgentConfig> = enabled_agents
        .iter()
        .filter(|a| a.enabled && a.id != "mock")
        .collect();

    if real_agents.is_empty() {
        return (persona.agent_id.clone(), persona.model.clone());
    }

    let has = |id: &str| real_agents.iter().any(|a| a.id == id);
    let fallback_first = || -> (Option<String>, Option<String>) {
        let first = real_agents[0];
        let model = non_empty_owned(Some(first.default_model.as_str()));
        (Some(first.id.clone()), model)
    };

    match intent {
        TurnIntent::QuickChat => {
            if has("agy") {
                (Some("agy".to_string()), Some("hydrogen".to_string()))
            } else if has("claude") {
                (Some("claude".to_string()), Some("haiku".to_string()))
            } else {
                fallback_first()
            }
        }
        TurnIntent::ToolAction => {
            if has("agy") {
                (Some("agy".to_string()), Some("neon".to_string()))
            } else if has("claude") {
                (Some("claude".to_string()), Some("sonnet".to_string()))
            } else {
                fallback_first()
            }
        }
        TurnIntent::DeepReasoning => {
            if has("claude") {
                (Some("claude".to_string()), Some("opus".to_string()))
            } else if has("agy") {
                (Some("agy".to_string()), Some("carbon".to_string()))
            } else {
                fallback_first()
            }
        }
        TurnIntent::DelegateWork => {
            if has("agy") {
                (Some("agy".to_string()), Some("neon".to_string()))
            } else if has("claude") {
                (Some("claude".to_string()), Some("sonnet".to_string()))
            } else {
                fallback_first()
            }
        }
    }
}

/// Unified turn router: respects pinned bots, runs fast heuristic classification,
/// optionally refines non-greeting user messages via `classify_with_llm`, and picks
/// the best enabled `(agent_id, model)`.
pub async fn route_turn(
    http: &reqwest::Client,
    allow_external_llm: bool,
    persona: &TeamPersonaRecord,
    event: &str,
    trigger_source: &str,
    enabled_agents: &[AgentConfig],
    is_pinned: bool,
) -> RouteDecision {
    if is_pinned {
        return RouteDecision {
            intent: "pinned".to_string(),
            agent_id: persona.agent_id.clone(),
            model: persona.model.clone(),
            reason: "Pinned to bot's configured model".to_string(),
            source: "pinned".to_string(),
        };
    }

    let (heuristic_intent, heuristic_reason) = classify_heuristic(event, trigger_source);

    let is_user_msg = trigger_source.trim().eq_ignore_ascii_case("user");
    let should_refine_with_llm =
        allow_external_llm && is_user_msg && !is_pure_greeting_or_ack(event);

    let (intent, reason, source) = if should_refine_with_llm {
        if let Some((llm_intent, llm_reason)) =
            classify_with_llm(http, event, trigger_source, &persona.role).await
        {
            (llm_intent, llm_reason, "llm")
        } else {
            (heuristic_intent, heuristic_reason, "heuristic")
        }
    } else {
        (heuristic_intent, heuristic_reason, "heuristic")
    };

    let (agent_id, model) = select_agent_and_model(intent, persona, enabled_agents);

    RouteDecision {
        intent: intent.as_str().to_string(),
        agent_id,
        model,
        reason,
        source: source.to_string(),
    }
}

/// Prompt execution guidance appended to a persona's turn envelope based on routed intent.
pub fn intent_prompt_hint(intent: &str) -> Option<&'static str> {
    match intent.trim().to_ascii_lowercase().as_str() {
        "quick_chat" => Some(
            "Routing note (quick_chat): Give a concise, natural conversational reply without unnecessary tool calls.",
        ),
        "tool_action" => Some(
            "Routing note (tool_action): Use relevant Clankers CLI tools (e.g. clankers grok-bot, clankers linear, clankers slack) to complete the request and report back clearly.",
        ),
        "deep_reasoning" => Some(
            "Routing note (deep_reasoning): Think carefully through architecture, UI/UX, or root-cause trade-offs and give a thorough, structured recommendation.",
        ),
        "delegate_work" => Some(
            "Routing note (delegate_work): For substantial repo/coding tasks, prefer staging an isolated Bot Inbox worktree chat via `clankers chats create --inbox --worktree --prompt ...` or posting a start_chat Action Card rather than editing repos directly here.",
        ),
        _ => None,
    }
}

// ============================================================================
// Domain-aware persona router
// ============================================================================

const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "been", "being", "but", "by", "can", "could",
    "did", "do", "does", "done", "for", "from", "get", "got", "had", "has", "have", "he", "her",
    "here", "him", "his", "how", "i", "if", "in", "into", "is", "it", "its", "just", "let",
    "like", "make", "may", "me", "more", "most", "my", "need", "no", "not", "now", "of", "on",
    "one", "only", "or", "our", "out", "over", "please", "really", "see", "she", "should", "so",
    "some", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this",
    "those", "to", "too", "up", "us", "use", "using", "very", "want", "was", "we", "were", "what",
    "when", "where", "which", "who", "why", "will", "with", "would", "you", "your",
    // Generic team/persona meta-words that shouldn't bias domain scoring
    "ai", "agent", "assistant", "bot", "chat", "check", "general", "help", "helpful", "hey", "hi",
    "hello", "message", "persona", "reply", "status", "task", "team", "teammate", "update",
    "user", "work",
];

/// Domain clusters enabling strong single-hit role/domain matching for specialized bots.
const DOMAIN_CLUSTERS: &[&[&str]] = &[
    &[
        "pm",
        "product",
        "linear",
        "roadmap",
        "backlog",
        "sprint",
        "milestone",
        "triage",
        "prioritize",
        "priority",
        "ticket",
        "stakeholder",
        "prd",
    ],
    &[
        "qa",
        "quality",
        "test",
        "testing",
        "verify",
        "verification",
        "regression",
        "bug",
        "repro",
        "e2e",
        "playwright",
        "flaky",
        "assertion",
        "coverage",
        "smoke",
    ],
    &[
        "security",
        "appsec",
        "audit",
        "vulnerability",
        "cve",
        "pentest",
        "threat",
        "auth",
        "permission",
        "token",
        "xss",
        "csrf",
        "injection",
        "secret",
        "compliance",
    ],
    &[
        "eng",
        "engineer",
        "engineering",
        "code",
        "refactor",
        "pr",
        "worktree",
        "backend",
        "frontend",
        "api",
        "database",
        "migration",
        "compile",
        "rust",
        "typescript",
        "architecture",
    ],
    &[
        "design",
        "designer",
        "ui",
        "ux",
        "layout",
        "styling",
        "figma",
        "typography",
        "accessibility",
        "a11y",
        "wireframe",
        "visual",
    ],
    &[
        "devops",
        "sre",
        "deploy",
        "deployment",
        "release",
        "ci",
        "cd",
        "pipeline",
        "docker",
        "kubernetes",
        "infra",
        "incident",
        "alert",
        "monitoring",
        "uptime",
        "rollback",
    ],
];

fn is_stopword(token: &str) -> bool {
    STOPWORDS.contains(&token)
}

fn normalize_domain_token(raw: &str) -> String {
    if raw.len() >= 5 && raw.ends_with("ies") {
        let mut s = raw[..raw.len() - 3].to_string();
        s.push('y');
        return s;
    }
    if raw.len() >= 4
        && raw.ends_with('s')
        && !raw.ends_with("ss")
        && !raw.ends_with("us")
        && !raw.ends_with("is")
    {
        return raw[..raw.len() - 1].to_string();
    }
    raw.to_string()
}

fn is_email_like(word: &str) -> bool {
    let trimmed = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '@');
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && local.chars().any(char::is_alphanumeric)
        && domain.chars().any(char::is_alphanumeric)
}

fn tokenize_domain_words(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for ws_word in text.to_lowercase().split_whitespace() {
        if is_email_like(ws_word) {
            continue;
        }
        for raw in ws_word
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 2)
        {
            if is_stopword(raw) {
                continue;
            }
            let norm = normalize_domain_token(raw);
            if norm.len() >= 2 && !is_stopword(&norm) {
                out.insert(norm);
            }
        }
    }
    out
}

/// Checks for `@identifier` with clean boundaries (avoids false positives on emails like `foo@pm.com`
/// or prefix collisions like `@pm` matching `@pm-lead`).
fn contains_at_mention(lower_haystack: &str, target: &str) -> bool {
    let target = target.trim().to_lowercase();
    if target.is_empty() {
        return false;
    }
    let needle = format!("@{target}");
    let mut offset = 0;
    while let Some(rel) = lower_haystack[offset..].find(&needle) {
        let idx = offset + rel;
        let end = idx + needle.len();
        let left_ok = lower_haystack[..idx]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric() && c != '_')
            .unwrap_or(true);
        let right_ok = lower_haystack[end..]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric() && c != '_' && c != '-')
            .unwrap_or(true);
        if left_ok && right_ok {
            return true;
        }
        let step = lower_haystack[idx..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        offset = idx + step;
    }
    false
}

/// Picks the best persona for a message using strict precedence:
/// 1. Explicit `@id` or `@name`
/// 2. Word-boundary name match
/// 3. Word-boundary role word match
/// 4. Domain keyword score against each enabled persona's `role` + `system_prompt`
///    (>= 2 distinct non-stopword hits or a strong role-domain hit)
/// 5. First enabled persona
/// 6. First persona
pub fn pick_best_persona<'a>(
    personas: &'a [TeamPersonaRecord],
    text: &str,
) -> Option<&'a TeamPersonaRecord> {
    if personas.is_empty() {
        return None;
    }

    let lower = text.to_lowercase();

    // 1. Explicit @id or @name
    for p in personas {
        if contains_at_mention(&lower, &p.id) || contains_at_mention(&lower, &p.name) {
            return Some(p);
        }
    }

    // 2. Word-boundary name match
    for p in personas {
        let name_lower = p.name.trim().to_lowercase();
        if !name_lower.is_empty() && contains_term(&lower, &name_lower) {
            return Some(p);
        }
    }

    // 3. Word-boundary role word match
    for p in personas {
        let role_lower = p.role.to_lowercase();
        if role_lower
            .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
            .any(|w| w.len() >= 2 && !is_stopword(w) && contains_term(&lower, w))
        {
            return Some(p);
        }
    }

    // 4. Domain keyword score against each enabled persona's role + system_prompt
    let msg_tokens = tokenize_domain_words(text);
    if !msg_tokens.is_empty() {
        let mut best: Option<(&'a TeamPersonaRecord, usize)> = None;

        for p in personas.iter().filter(|p| p.enabled) {
            let role_tokens = tokenize_domain_words(&p.role);
            let mut persona_tokens = tokenize_domain_words(&p.system_prompt);
            persona_tokens.extend(role_tokens.iter().cloned());

            let distinct_hits = msg_tokens
                .iter()
                .filter(|tok| persona_tokens.contains(*tok))
                .count();
            let role_hits = msg_tokens
                .iter()
                .filter(|tok| role_tokens.contains(*tok))
                .count();

            let mut strong_domain_hits: usize = 0;
            let mut strong_domain_bonus: usize = 0;
            for cluster in DOMAIN_CLUSTERS {
                let msg_in_cluster = cluster.iter().any(|kw| msg_tokens.contains(*kw));
                if !msg_in_cluster {
                    continue;
                }
                let role_in_cluster = cluster.iter().any(|kw| role_tokens.contains(*kw));
                let prompt_in_cluster = cluster.iter().any(|kw| persona_tokens.contains(*kw));
                if role_in_cluster {
                    strong_domain_hits += 1;
                    strong_domain_bonus += 2;
                } else if prompt_in_cluster {
                    strong_domain_hits += 1;
                    strong_domain_bonus += 1;
                }
            }

            let qualifies = distinct_hits >= 2 || strong_domain_hits >= 1;
            if qualifies {
                let score = distinct_hits * 3 + role_hits * 2 + strong_domain_bonus;
                if best.map(|(_, s)| score > s).unwrap_or(true) {
                    best = Some((p, score));
                }
            }
        }

        if let Some((winner, _)) = best {
            return Some(winner);
        }
    }

    // 5. First enabled persona
    // 6. First persona
    personas.iter().find(|p| p.enabled).or_else(|| personas.first())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    fn mk_persona(
        id: &str,
        name: &str,
        role: &str,
        system_prompt: &str,
        enabled: bool,
        runtime: &str,
        agent_id: Option<&str>,
        model: Option<&str>,
    ) -> TeamPersonaRecord {
        // Deserialize from JSON so tests remain forward-compatible with defaulted fields (e.g. routing_mode).
        serde_json::from_value(json!({
            "id": id,
            "name": name,
            "role": role,
            "initials": "TB",
            "accent": "#5e6ad2",
            "status": "online",
            "system_prompt": system_prompt,
            "enabled": enabled,
            "schedule_minutes": 0,
            "sources": ["linear", "chats"],
            "last_run_at": null,
            "is_builtin": false,
            "runtime": runtime,
            "agent_id": agent_id,
            "model": model,
            "workspace_dir": "",
            "avatar": null,
            "last_error": null,
            "cron_expr": null,
            "event_subscriptions": []
        }))
        .expect("valid TeamPersonaRecord test fixture")
    }

    fn mk_agent(id: &str, default_model: &str, enabled: bool) -> AgentConfig {
        AgentConfig {
            id: id.to_string(),
            name: id.to_uppercase(),
            description: String::new(),
            transport: "acp".to_string(),
            command: id.to_string(),
            args: Vec::new(),
            env: HashMap::new(),
            default_model: default_model.to_string(),
            enabled,
            builtin: matches!(id, "agy" | "claude"),
        }
    }

    #[test]
    fn turn_intent_round_trip() {
        for (intent, expected) in [
            (TurnIntent::QuickChat, "quick_chat"),
            (TurnIntent::ToolAction, "tool_action"),
            (TurnIntent::DeepReasoning, "deep_reasoning"),
            (TurnIntent::DelegateWork, "delegate_work"),
        ] {
            assert_eq!(intent.as_str(), expected);
            assert_eq!(TurnIntent::from_str_opt(expected), Some(intent));
            assert_eq!(
                TurnIntent::from_str_opt(&format!("  {}  ", expected.to_uppercase())),
                Some(intent)
            );
        }
        assert_eq!(TurnIntent::from_str_opt("pinned"), None);
        assert_eq!(TurnIntent::from_str_opt(""), None);
    }

    #[test]
    fn heuristic_classifies_quick_chat_greetings_and_short_casual() {
        for msg in [
            "hi",
            "Hey!",
            "@roger hello!",
            "thanks so much",
            "ping",
            "how are you?",
            "what are you up to?",
            "sounds good!",
            "coffee sounds great today",
        ] {
            let (intent, reason) = classify_heuristic(msg, "user");
            assert_eq!(intent, TurnIntent::QuickChat, "failed for: {msg}");
            assert!(!reason.is_empty());
            assert!(reason.chars().count() <= 80);
        }
    }

    #[test]
    fn heuristic_classifies_deep_reasoning() {
        for msg in [
            "Redesign the sidebar layout and styling for better UX",
            "Write an architecture RFC for our multi-workspace sync",
            "Let's compare the trade-offs between SQLite WAL and Postgres",
            "Debug the root cause of the concurrency race condition in runner",
            "Perform a security audit on our session token auth flow",
            "Draft a design-doc and implementation plan for permissions",
        ] {
            let (intent, reason) = classify_heuristic(msg, "user");
            assert_eq!(intent, TurnIntent::DeepReasoning, "failed for: {msg}");
            assert!(reason.chars().count() <= 80);
        }
    }

    #[test]
    fn heuristic_classifies_delegate_work_for_user_and_grok_bot() {
        for (msg, src) in [
            ("Fix the login redirect bug and open a PR", "user"),
            ("Implement rate limiting and write tests", "user"),
            ("Refactor the database layer into smaller modules", "user"),
            ("Add feature flag support in a new worktree", "user"),
            ("Stage this patch in the bot inbox and ship it", "user"),
            ("Migrate the settings schema to v2", "grok-bot:pm"),
            ("Build a new webhook handler for Linear", "grok-bot:eng"),
        ] {
            let (intent, reason) = classify_heuristic(msg, src);
            assert_eq!(intent, TurnIntent::DelegateWork, "failed for: {msg} ({src})");
            assert!(reason.chars().count() <= 80);
        }

        // Non-user / non-grok-bot trigger source should NOT classify as DelegateWork.
        let (intent, _) = classify_heuristic("fix the broken workflow", "webhook");
        assert_ne!(intent, TurnIntent::DelegateWork);
    }

    #[test]
    fn heuristic_classifies_tool_action_and_scheduled_triggers() {
        for (msg, src) in [
            ("Say hi to the PM grokbot for me", "user"),
            ("Ask the product manager about Q3 priorities", "user"),
            ("Check Linear for any open P1 tickets", "user"),
            ("Search Slack for the deployment status", "user"),
            ("Notify QA about the new release candidate", "user"),
            ("Tell the PM we finished the sprint review", "user"),
            ("Can you check if the build status is green?", "user"),
            ("grok_bot_response", "grok-bot:pm"),
            ("scheduled_run", "schedule"),
            ("manual_run", "manual"),
            ("chat completed: ENG-42", "chat_completed"),
        ] {
            let (intent, reason) = classify_heuristic(msg, src);
            assert_eq!(intent, TurnIntent::ToolAction, "failed for: {msg} ({src})");
            assert!(reason.chars().count() <= 80);
        }
    }

    #[test]
    fn heuristic_avoids_substring_false_positives() {
        // "prefix" contains "fix", "task" contains "ask", "relationship" contains "ship"
        let (intent, _) = classify_heuristic("nice prefix on that", "user");
        assert_eq!(intent, TurnIntent::QuickChat);

        let (intent, _) = classify_heuristic("good relationship", "user");
        assert_eq!(intent, TurnIntent::QuickChat);

        // "npm" contains "pm", "equal" contains "qa"
        let (intent, _) = classify_heuristic("equal vibes", "user");
        assert_eq!(intent, TurnIntent::QuickChat);
    }

    #[test]
    fn parse_llm_classification_handles_raw_fenced_and_invalid_json() {
        let raw = r#"{"intent":"deep_reasoning","reason":"Needs UI architecture review"}"#;
        assert_eq!(
            parse_llm_classification(raw),
            Some((
                TurnIntent::DeepReasoning,
                "Needs UI architecture review".to_string()
            ))
        );

        let fenced = "```json\n{\"intent\": \"delegate_work\", \"reason\": \"Implement endpoint\"}\n```";
        assert_eq!(
            parse_llm_classification(fenced),
            Some((TurnIntent::DelegateWork, "Implement endpoint".to_string()))
        );

        let prose_wrapped = "Here is the classification:\n{\"intent\":\"quick_chat\",\"reason\":\"\"}\nThanks!";
        let parsed = parse_llm_classification(prose_wrapped).expect("should parse");
        assert_eq!(parsed.0, TurnIntent::QuickChat);
        assert!(!parsed.1.is_empty());

        let long_reason = format!(
            r#"{{"intent":"tool_action","reason":"{}"}}"#,
            "a".repeat(120)
        );
        let parsed_long = parse_llm_classification(&long_reason).expect("should parse");
        assert!(parsed_long.1.chars().count() <= 80);

        assert_eq!(
            parse_llm_classification(r#"{"intent":"unknown_intent","reason":"nope"}"#),
            None
        );
        assert_eq!(parse_llm_classification("not json at all"), None);
    }

    #[test]
    fn select_agent_and_model_both_agy_and_claude() {
        let persona = mk_persona("pm", "Maya", "PM", "", true, "acp", Some("agy"), None);
        let agents = vec![
            mk_agent("mock", "mock-1", true),
            mk_agent("agy", "neon", true),
            mk_agent("claude", "sonnet", true),
        ];

        assert_eq!(
            select_agent_and_model(TurnIntent::QuickChat, &persona, &agents),
            (Some("agy".into()), Some("hydrogen".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::ToolAction, &persona, &agents),
            (Some("agy".into()), Some("neon".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::DeepReasoning, &persona, &agents),
            (Some("claude".into()), Some("opus".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::DelegateWork, &persona, &agents),
            (Some("agy".into()), Some("neon".into()))
        );
    }

    #[test]
    fn select_agent_and_model_agy_only() {
        let persona = mk_persona("pm", "Maya", "PM", "", true, "acp", Some("agy"), None);
        let agents = vec![
            mk_agent("agy", "neon", true),
            mk_agent("claude", "sonnet", false),
        ];

        assert_eq!(
            select_agent_and_model(TurnIntent::QuickChat, &persona, &agents),
            (Some("agy".into()), Some("hydrogen".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::ToolAction, &persona, &agents),
            (Some("agy".into()), Some("neon".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::DeepReasoning, &persona, &agents),
            (Some("agy".into()), Some("carbon".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::DelegateWork, &persona, &agents),
            (Some("agy".into()), Some("neon".into()))
        );
    }

    #[test]
    fn select_agent_and_model_claude_only() {
        let persona = mk_persona("pm", "Maya", "PM", "", true, "acp", Some("claude"), None);
        let agents = vec![
            mk_agent("agy", "neon", false),
            mk_agent("claude", "sonnet", true),
        ];

        assert_eq!(
            select_agent_and_model(TurnIntent::QuickChat, &persona, &agents),
            (Some("claude".into()), Some("haiku".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::ToolAction, &persona, &agents),
            (Some("claude".into()), Some("sonnet".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::DeepReasoning, &persona, &agents),
            (Some("claude".into()), Some("opus".into()))
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::DelegateWork, &persona, &agents),
            (Some("claude".into()), Some("sonnet".into()))
        );
    }

    #[test]
    fn select_agent_and_model_cursor_mock_and_custom_fallback() {
        let cursor_default = mk_persona("c1", "Grok", "PM", "", true, "cursor", None, None);
        let agents = vec![mk_agent("agy", "neon", true), mk_agent("claude", "sonnet", true)];
        assert_eq!(
            select_agent_and_model(TurnIntent::DeepReasoning, &cursor_default, &agents),
            (Some("cursor".into()), Some("grok".into()))
        );

        let cursor_custom = mk_persona(
            "c2",
            "Grok",
            "PM",
            "",
            true,
            "cursor",
            None,
            Some("grok-code-fast"),
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::QuickChat, &cursor_custom, &agents),
            (Some("cursor".into()), Some("grok-code-fast".into()))
        );

        // Mock-only falls back to persona.agent_id / persona.model (never forces mock on unrelated persona)
        let mock_only = vec![mk_agent("mock", "mock-1", true)];
        let acp_persona = mk_persona(
            "p1",
            "Ada",
            "Eng",
            "",
            true,
            "acp",
            Some("custom-agent"),
            Some("custom-model"),
        );
        assert_eq!(
            select_agent_and_model(TurnIntent::ToolAction, &acp_persona, &mock_only),
            (Some("custom-agent".into()), Some("custom-model".into()))
        );

        // Custom non-mock enabled agent falls back to first enabled agent + its default_model
        let custom_agents = vec![mk_agent("codex", "gpt-5-codex", true)];
        assert_eq!(
            select_agent_and_model(TurnIntent::DeepReasoning, &acp_persona, &custom_agents),
            (Some("codex".into()), Some("gpt-5-codex".into()))
        );
    }

    #[tokio::test]
    async fn route_turn_respects_pinned_and_auto_modes() {
        let http = reqwest::Client::new();
        let persona = mk_persona(
            "eng",
            "Devon",
            "Tech Lead",
            "Rust backend engineer",
            true,
            "acp",
            Some("claude"),
            Some("sonnet"),
        );
        let agents = vec![
            mk_agent("agy", "neon", true),
            mk_agent("claude", "sonnet", true),
        ];

        let pinned = route_turn(
            &http,
            true,
            &persona,
            "hi!",
            "user",
            &agents,
            true,
        )
        .await;
        assert_eq!(pinned.intent, "pinned");
        assert_eq!(pinned.agent_id.as_deref(), Some("claude"));
        assert_eq!(pinned.model.as_deref(), Some("sonnet"));
        assert_eq!(pinned.source, "pinned");
        assert_eq!(pinned.reason, "Pinned to bot's configured model");

        let quick = route_turn(&http, true, &persona, "hey!", "user", &agents, false).await;
        assert_eq!(quick.intent, "quick_chat");
        assert_eq!(quick.agent_id.as_deref(), Some("agy"));
        assert_eq!(quick.model.as_deref(), Some("hydrogen"));
        assert_eq!(quick.source, "heuristic");

        let deep = route_turn(
            &http,
            true,
            &persona,
            "Review the architecture and trade-offs for our auth design",
            "user",
            &agents,
            false,
        )
        .await;
        assert_eq!(deep.intent, "deep_reasoning");
        assert_eq!(deep.agent_id.as_deref(), Some("claude"));
        assert_eq!(deep.model.as_deref(), Some("opus"));
        assert_eq!(deep.source, "heuristic");

        let delegate = route_turn(
            &http,
            false,
            &persona,
            "Implement the pagination endpoint and open a PR",
            "user",
            &agents,
            false,
        )
        .await;
        assert_eq!(delegate.intent, "delegate_work");
        assert_eq!(delegate.agent_id.as_deref(), Some("agy"));
        assert_eq!(delegate.model.as_deref(), Some("neon"));
        assert_eq!(delegate.source, "heuristic");

        // classify_with_llm is always disabled in tests
        assert!(classify_with_llm(&http, "anything", "user", "PM")
            .await
            .is_none());
    }

    #[test]
    fn intent_prompt_hint_returns_exact_notes() {
        assert_eq!(
            intent_prompt_hint("quick_chat"),
            Some("Routing note (quick_chat): Give a concise, natural conversational reply without unnecessary tool calls.")
        );
        assert_eq!(
            intent_prompt_hint("tool_action"),
            Some("Routing note (tool_action): Use relevant Clankers CLI tools (e.g. clankers grok-bot, clankers linear, clankers slack) to complete the request and report back clearly.")
        );
        assert_eq!(
            intent_prompt_hint("deep_reasoning"),
            Some("Routing note (deep_reasoning): Think carefully through architecture, UI/UX, or root-cause trade-offs and give a thorough, structured recommendation.")
        );
        assert_eq!(
            intent_prompt_hint("delegate_work"),
            Some("Routing note (delegate_work): For substantial repo/coding tasks, prefer staging an isolated Bot Inbox worktree chat via `clankers chats create --inbox --worktree --prompt ...` or posting a start_chat Action Card rather than editing repos directly here.")
        );
        assert_eq!(intent_prompt_hint("pinned"), None);
        assert_eq!(intent_prompt_hint("other"), None);
    }

    #[test]
    fn pick_best_persona_precedence_and_domain_scoring() {
        assert!(pick_best_persona(&[], "hello").is_none());

        let pm = mk_persona(
            "pm",
            "Maya",
            "PM",
            "You manage the Linear backlog, product roadmap, and sprint triage.",
            true,
            "acp",
            Some("agy"),
            None,
        );
        let eng = mk_persona(
            "eng",
            "Devon",
            "Tech Lead",
            "You handle Rust backend architecture, database migrations, and code reviews.",
            true,
            "acp",
            Some("agy"),
            None,
        );
        let qa = mk_persona(
            "qa",
            "Sora",
            "QA",
            "You verify builds, run Playwright regression tests, and catch flaky bugs.",
            true,
            "acp",
            Some("agy"),
            None,
        );
        let sec = mk_persona(
            "sec",
            "Cipher",
            "AppSec",
            "You perform security audits, review auth tokens, and check for vulnerabilities.",
            true,
            "acp",
            Some("claude"),
            None,
        );
        let billing = mk_persona(
            "billing",
            "Penny",
            "Finance",
            "You handle Stripe invoices, refunds, and subscription upgrades.",
            true,
            "acp",
            Some("agy"),
            None,
        );
        let team = vec![pm.clone(), eng.clone(), qa.clone(), sec.clone(), billing.clone()];

        // 1. Explicit @id or @name beats everything else (even other personas' domain words)
        assert_eq!(
            pick_best_persona(&team, "@eng check the Linear tickets and QA bugs")
                .unwrap()
                .id,
            "eng"
        );
        assert_eq!(
            pick_best_persona(&team, "Hey @Sora can you look at this?").unwrap().id,
            "qa"
        );
        // Email address should NOT trigger @id false positive
        assert_eq!(
            pick_best_persona(&team, "send Stripe refund invoice to test@eng.com")
                .unwrap()
                .id,
            "billing"
        );

        // 2. Word-boundary name match
        assert_eq!(
            pick_best_persona(&team, "Devon can you check the roadmap?").unwrap().id,
            "eng"
        );

        // 3. Word-boundary role match
        assert_eq!(
            pick_best_persona(&team, "Need QA on this build please").unwrap().id,
            "qa"
        );

        // 4a. Strong role-domain single hit (security/audit, qa/verify, pm/linear)
        assert_eq!(
            pick_best_persona(&team, "Please run an audit on this endpoint")
                .unwrap()
                .id,
            "sec"
        );
        assert_eq!(
            pick_best_persona(&team, "Can you verify the login flow?").unwrap().id,
            "qa"
        );
        assert_eq!(
            pick_best_persona(&team, "What is on Linear right now?").unwrap().id,
            "pm"
        );

        // 4b. General non-stopword domain overlap (>= 2 distinct keyword hits for custom persona)
        assert_eq!(
            pick_best_persona(&team, "Customer asked for a Stripe refund on their invoice")
                .unwrap()
                .id,
            "billing"
        );

        // 4c. Role-aligned persona wins tie when multiple personas mention the same domain keyword
        let mut eng_with_linear = eng.clone();
        eng_with_linear.system_prompt =
            "You build Rust features and update Linear status when done.".to_string();
        let tie_team = vec![eng_with_linear, pm.clone()];
        assert_eq!(
            pick_best_persona(&tie_team, "What is on Linear today?")
                .unwrap()
                .id,
            "pm"
        );

        // 5. Fallback to first enabled persona when no match
        assert_eq!(
            pick_best_persona(&team, "good morning everyone").unwrap().id,
            "pm"
        );

        // Disabled persona skipped for domain scoring and first-enabled fallback
        let mut disabled_pm = pm.clone();
        disabled_pm.enabled = false;
        let mut disabled_sec = sec.clone();
        disabled_sec.enabled = false;
        let mixed = vec![disabled_pm.clone(), eng.clone(), disabled_sec.clone()];
        assert_eq!(
            pick_best_persona(&mixed, "good morning").unwrap().id,
            "eng"
        );
        assert_eq!(
            pick_best_persona(&mixed, "run an audit").unwrap().id,
            "eng"
        );

        // 6. Fallback to first persona when all are disabled
        let mut disabled_eng = eng.clone();
        disabled_eng.enabled = false;
        let all_disabled = vec![disabled_pm, disabled_eng];
        assert_eq!(
            pick_best_persona(&all_disabled, "hello").unwrap().id,
            "pm"
        );
    }
}
