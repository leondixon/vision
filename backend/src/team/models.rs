use crate::models::AttachedContextItem;
use serde::{Deserialize, Serialize};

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
    pub status: String, // "pending" | "started" | "dismissed"
    pub started_chat_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMessageRecord {
    pub id: String,
    pub author_kind: String, // "persona" | "user"
    pub persona_id: Option<String>,
    pub text: String,
    pub created_at: String,
    pub action_card: Option<TeamActionCardRecord>,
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

#[derive(Debug, Clone, Deserialize)]
pub struct CreatePersonaReq {
    pub name: String,
    pub role: String,
    pub initials: Option<String>,
    pub accent: Option<String>,
    #[serde(default)]
    pub system_prompt: String,
    pub enabled: Option<bool>,
    pub schedule_minutes: Option<i64>,
    pub sources: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdatePersonaReq {
    pub name: Option<String>,
    pub role: Option<String>,
    pub initials: Option<String>,
    pub accent: Option<String>,
    pub system_prompt: Option<String>,
    pub enabled: Option<bool>,
    pub schedule_minutes: Option<i64>,
    pub sources: Option<Vec<String>>,
    pub status: Option<String>,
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
    #[serde(rename = "team_reset")]
    Reset,
}

pub fn is_valid_persona_status(s: &str) -> bool {
    matches!(s, "online" | "idle" | "running")
}

pub fn is_valid_card_status(s: &str) -> bool {
    matches!(s, "pending" | "started" | "dismissed")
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
