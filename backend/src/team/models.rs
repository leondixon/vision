use crate::models::{AttachedContextItem, ToolCallRecord};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

pub fn default_persona_runtime() -> String {
    "llm".to_string()
}

pub fn default_routing_mode() -> String {
    "auto".to_string()
}

pub fn is_valid_routing_mode(s: &str) -> bool {
    matches!(s, "auto" | "pinned")
}

pub fn default_card_kind() -> String {
    "chat".to_string()
}

pub fn default_card_action_type() -> String {
    "start_chat".to_string()
}

fn deserialize_double_option<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TeamPersonaRecord {
    pub id: String,
    pub name: String,
    pub role: String,
    pub initials: String,
    pub accent: String,
    pub status: String, // "online" | "idle" | "running"
    pub system_prompt: String,
    pub enabled: bool,
    pub schedule_minutes: i64,
    pub sources: Vec<String>,
    pub last_run_at: Option<String>,
    pub is_builtin: bool,
    #[serde(default = "default_persona_runtime")]
    pub runtime: String, // "llm" | "acp" | "cursor"
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub workspace_dir: String, // derived, absolute; NOT stored in DB
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub cron_expr: Option<String>,
    #[serde(default)]
    pub event_subscriptions: Vec<String>,
    #[serde(default = "default_routing_mode")]
    pub routing_mode: String, // "auto" | "pinned"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamActionCardRecord {
    pub id: String,
    pub message_id: String,
    pub kind: String, // "linear" | "pr" | "qa" | "chat"
    pub ref_code: String,
    pub title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub suggested_prompt: String,
    pub context_item: Option<AttachedContextItem>,
    pub status: String, // "pending" | "started" | "dismissed" | "approved"
    pub started_chat_id: Option<String>,
    #[serde(default = "default_card_action_type")]
    pub action_type: String, // "start_chat" | "open_chat" | "open_url" | "confirm"
    #[serde(default)]
    pub action_label: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub use_worktree: Option<bool>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, rename = "chat_id")]
    pub target_chat_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TeamTurnRoute {
    pub intent: String, // "quick_chat" | "tool_action" | "deep_reasoning" | "delegate_work" | "pinned"
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    pub reason: String,
    pub source: String, // "llm" | "heuristic" | "pinned"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMessageRecord {
    pub id: String,
    pub author_kind: String, // "persona" | "user"
    pub persona_id: Option<String>,
    pub text: String,
    pub created_at: String,
    pub action_card: Option<TeamActionCardRecord>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallRecord>,
    #[serde(default)]
    pub thoughts: Vec<String>,
    #[serde(default)]
    pub route: Option<TeamTurnRoute>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TeamChatOutcomeRecord {
    pub chat_id: String,
    pub title: String,
    pub project_name: Option<String>,
    pub status: String, // "started" | "active" | "completed" | "blocked"
    pub summary: Option<String>,
    pub card_id: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TeamTriggerRecord {
    pub id: String, // "trg_<uuid>"
    pub persona_id: String,
    pub source: String,
    pub event: String,
    pub payload: Option<Value>,
    pub dedupe_key: Option<String>,
    pub status: String, // "queued" | "running" | "done" | "failed"
    pub error: Option<String>,
    pub message_id: Option<String>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct TeamRunnerInfo {
    pub running_persona_ids: Vec<String>,
    pub last_tick_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamStateResponse {
    pub personas: Vec<TeamPersonaRecord>,
    pub messages: Vec<TeamMessageRecord>,
    pub chat_outcomes: Vec<TeamChatOutcomeRecord>,
    pub runner: TeamRunnerInfo,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CreatePersonaReq {
    pub name: String,
    pub role: String,
    pub initials: Option<String>,
    pub accent: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub system_prompt: String,
    pub enabled: Option<bool>,
    pub schedule_minutes: Option<i64>,
    pub sources: Option<Vec<String>>,
    #[serde(default)]
    pub runtime: Option<String>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub cron_expr: Option<String>,
    #[serde(default)]
    pub event_subscriptions: Option<Vec<String>>,
    #[serde(default)]
    pub routing_mode: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdatePersonaReq {
    pub name: Option<String>,
    pub role: Option<String>,
    pub initials: Option<String>,
    pub accent: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    pub system_prompt: Option<String>,
    pub enabled: Option<bool>,
    pub schedule_minutes: Option<i64>,
    pub sources: Option<Vec<String>>,
    pub status: Option<String>,
    pub runtime: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub agent_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub model: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub cron_expr: Option<Option<String>>,
    #[serde(default)]
    pub event_subscriptions: Option<Vec<String>>,
    #[serde(default)]
    pub routing_mode: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTeamMessageReq {
    pub text: String,
    pub persona_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateTeamMessageResponse {
    pub user_message: TeamMessageRecord,
    pub reply_pending: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateCardStatusReq {
    pub status: String,
    pub started_chat_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertChatOutcomeReq {
    pub chat_id: String,
    pub title: String,
    pub project_name: Option<String>,
    pub status: String,
    pub summary: Option<String>,
    pub card_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TriggerPersonaReq {
    pub event: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub payload: Option<Value>,
    #[serde(default)]
    pub dedupe_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerPersonaResponse {
    pub trigger_id: String,
    pub persona_id: String,
    pub status: String, // "started" | "queued" | "deduped"
    pub runtime: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct NewActionCardReq {
    #[serde(default = "default_card_kind")]
    pub kind: String, // "linear" | "pr" | "qa" | "chat"
    pub ref_code: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub suggested_prompt: String,
    #[serde(default)]
    pub context_item: Option<AttachedContextItem>,
    #[serde(default = "default_card_action_type")]
    pub action_type: String, // "start_chat" | "open_chat" | "open_url" | "confirm"
    #[serde(default)]
    pub action_label: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub use_worktree: Option<bool>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default, rename = "chat_id")]
    pub target_chat_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PersonaPostReq {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub action_card: Option<NewActionCardReq>,
    #[serde(default)]
    pub reply_to_trigger_id: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersonaBuilderDraft {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub initials: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default = "default_persona_runtime")]
    pub runtime: String, // "llm" | "acp" | "cursor"
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub schedule_minutes: i64,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for PersonaBuilderDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            role: String::new(),
            initials: None,
            accent: None,
            avatar: None,
            system_prompt: String::new(),
            runtime: default_persona_runtime(),
            agent_id: None,
            model: None,
            schedule_minutes: 0,
            sources: vec!["linear".to_string(), "chats".to_string()],
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaBuilderMessage {
    pub role: String, // "user" | "assistant"
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PersonaBuilderChatReq {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub messages: Vec<PersonaBuilderMessage>,
    #[serde(default)]
    pub draft: Option<PersonaBuilderDraft>,
    #[serde(default)]
    pub agent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersonaBuilderChatResp {
    pub reply: String,
    pub draft: Option<PersonaBuilderDraft>,
    #[serde(default)]
    pub suggestions: Vec<String>,
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub create_now: bool,
    pub provider: String,
}

#[derive(Debug, Clone)]
pub struct NewActionCard {
    pub id: Option<String>,
    pub kind: String,
    pub ref_code: String,
    pub title: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub suggested_prompt: String,
    pub context_item: Option<AttachedContextItem>,
    pub action_type: String,
    pub action_label: Option<String>,
    pub project_id: Option<String>,
    pub branch: Option<String>,
    pub use_worktree: Option<bool>,
    pub agent_id: Option<String>,
    pub model: Option<String>,
    pub url: Option<String>,
    pub target_chat_id: Option<String>,
}

impl Default for NewActionCard {
    fn default() -> Self {
        Self {
            id: None,
            kind: default_card_kind(),
            ref_code: String::new(),
            title: String::new(),
            summary: String::new(),
            tags: Vec::new(),
            suggested_prompt: String::new(),
            context_item: None,
            action_type: default_card_action_type(),
            action_label: None,
            project_id: None,
            branch: None,
            use_worktree: None,
            agent_id: None,
            model: None,
            url: None,
            target_chat_id: None,
        }
    }
}

/// Flat top-level JSON WebSocket events broadcast over `/api/ws`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TeamWsEvent {
    #[serde(rename = "team_message_created")]
    MessageCreated { message: TeamMessageRecord },
    #[serde(rename = "team_card_updated")]
    CardUpdated { card: TeamActionCardRecord },
    #[serde(rename = "team_persona_updated")]
    PersonaUpdated { persona: TeamPersonaRecord },
    #[serde(rename = "team_persona_deleted")]
    PersonaDeleted { persona_id: String },
    #[serde(rename = "team_runner_status")]
    RunnerStatus {
        persona_id: String,
        running: bool,
        detail: Option<String>,
    },
    #[serde(rename = "team_trigger_updated")]
    TriggerUpdated { trigger: TeamTriggerRecord },
    #[serde(rename = "team_stream_delta")]
    StreamDelta {
        persona_id: String,
        trigger_id: String,
        delta: String,
    },
    #[serde(rename = "team_stream_tool_call")]
    StreamToolCall {
        persona_id: String,
        trigger_id: String,
        tool_call: ToolCallRecord,
    },
    #[serde(rename = "team_stream_thought")]
    StreamThought {
        persona_id: String,
        trigger_id: String,
        thought: String,
    },
    #[serde(rename = "team_stream_route")]
    StreamRoute {
        persona_id: String,
        trigger_id: String,
        route: TeamTurnRoute,
    },
    #[serde(rename = "team_reset")]
    Reset,
}

/// Persona IDs must match `^[a-z0-9_-]{1,64}$`.
pub fn is_valid_persona_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

pub const VALID_PERSONA_AVATARS: [&str; 20] = [
    "roger",
    "envoy",
    "vanguard",
    "sentinel",
    "astro",
    "spectre",
    "forge",
    "nova",
    "bolt",
    "echo",
    "pixel",
    "titan",
    "spark",
    "orbit",
    "gizmo",
    "cipher",
    "atlas",
    "prism",
    "flux",
    "zenith",
];

pub fn is_valid_persona_avatar(s: &str) -> bool {
    VALID_PERSONA_AVATARS.contains(&s)
}

/// Validates and normalizes an optional avatar string.
/// Empty or whitespace-only strings normalize to `Ok(None)`.
/// Unknown non-empty strings return `Err(...)`.
pub fn normalize_persona_avatar(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let norm = s.to_ascii_lowercase();
    if !is_valid_persona_avatar(&norm) {
        return Err(format!(
            "Invalid persona avatar '{norm}': expected one of {}",
            VALID_PERSONA_AVATARS.join(", ")
        ));
    }
    Ok(Some(norm))
}

/// Deterministically selects one of the 20 canonical avatar IDs from a seed (persona ID or name).
pub fn default_persona_avatar(seed: &str) -> &'static str {
    match seed {
        "pm" => "envoy",
        "eng" => "vanguard",
        "qa" => "sentinel",
        _ => {
            let mut hash: u32 = 2166136261;
            for b in seed.bytes() {
                hash ^= b as u32;
                hash = hash.wrapping_mul(16777619);
            }
            VALID_PERSONA_AVATARS[(hash as usize) % VALID_PERSONA_AVATARS.len()]
        }
    }
}

pub fn is_valid_persona_runtime(s: &str) -> bool {
    matches!(s, "llm" | "acp" | "cursor")
}

pub fn is_valid_persona_status(s: &str) -> bool {
    matches!(s, "online" | "idle" | "running")
}

pub fn is_valid_card_status(s: &str) -> bool {
    matches!(s, "pending" | "started" | "dismissed" | "approved")
}

pub fn is_valid_card_kind(s: &str) -> bool {
    matches!(s, "linear" | "pr" | "qa" | "chat")
}

pub fn is_valid_card_action_type(s: &str) -> bool {
    matches!(s, "start_chat" | "open_chat" | "open_url" | "confirm")
}

pub fn is_valid_trigger_source(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

pub const VALID_EVENT_SUBSCRIPTIONS: [&str; 3] = [
    "linear.issue",
    "chat.completed",
    "grok_bot.reply",
];

pub fn is_valid_event_subscription(s: &str) -> bool {
    VALID_EVENT_SUBSCRIPTIONS.contains(&s)
}

/// Validates, trims, lowercases, and deduplicates persona event subscriptions.
pub fn normalize_and_validate_event_subscriptions(
    raw: Vec<String>,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for item in raw {
        let norm = item.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if !is_valid_event_subscription(&norm) {
            return Err(format!(
                "Invalid event subscription '{norm}': expected one of {}",
                VALID_EVENT_SUBSCRIPTIONS.join(", ")
            ));
        }
        if !out.contains(&norm) {
            out.push(norm);
        }
    }
    Ok(out)
}

/// Validates and normalizes an optional 5-field cron expression using `crate::team::cron::validate_cron_expr`.
/// None or empty/whitespace-only strings normalize to `Ok(None)`.
pub fn normalize_and_validate_cron_expr(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let normalized = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::team::cron::validate_cron_expr(&normalized)?;
    Ok(Some(normalized))
}

pub fn is_valid_outcome_status(s: &str) -> bool {
    matches!(s, "started" | "active" | "completed" | "blocked")
}

pub fn derive_initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().filter(|w| !w.is_empty()).collect();
    if words.len() >= 2 {
        let a = words[0].chars().next().unwrap_or('A');
        let b = words[1].chars().next().unwrap_or('I');
        format!("{}{}", a, b).to_uppercase()
    } else if let Some(first) = words.first() {
        let chars: Vec<char> = first.chars().take(2).collect();
        if chars.len() == 2 {
            format!("{}{}", chars[0], chars[1]).to_uppercase()
        } else if let Some(c) = chars.first() {
            c.to_uppercase().to_string()
        } else {
            "AI".to_string()
        }
    } else {
        "AI".to_string()
    }
}
