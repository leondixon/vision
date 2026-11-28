use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub shape: String,
    pub color: String,
    pub description: String,
    pub system_prompt: String,
    pub is_private: bool,
    pub pinned: bool,
    pub section: Option<String>,
    pub hidden: bool,
    pub unread_count: i64,
    pub voice: String,
    pub voice_speed: String,
    pub language: String,
    pub computer_status: String,
    pub last_message_preview: String,
    pub last_message_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateBotReq {
    pub name: String,
    pub shape: String,
    pub color: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub system_prompt: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateBotReq {
    pub name: Option<String>,
    pub shape: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
    pub system_prompt: Option<String>,
    pub is_private: Option<bool>,
    pub pinned: Option<bool>,
    pub section: Option<Option<String>>,
    pub hidden: Option<bool>,
    pub unread_count: Option<i64>,
    pub voice: Option<String>,
    pub voice_speed: Option<String>,
    pub language: Option<String>,
    pub computer_status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    pub filename: String,
    pub original_name: String,
    pub mime: String,
    pub size: u64,
    pub url: String,
    pub is_image: bool,
    pub source: String, // "user" | "bot"
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardOption {
    pub letter: String,
    pub label: String,
    #[serde(default)]
    pub is_other: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractiveCard {
    pub question: String,
    pub options: Vec<CardOption>,
    pub answered_index: Option<usize>,
    pub dismissed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub bot_id: String,
    pub role: String, // "user" | "assistant"
    pub content: String,
    pub reply_to_id: Option<String>,
    pub attachments: Vec<Attachment>,
    pub card: Option<InteractiveCard>,
    pub reactions: Vec<Reaction>,
    pub request_id: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendMessageReq {
    pub content: String,
    pub reply_to_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToggleReactionReq {
    pub emoji: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CardAnswerReq {
    pub option_index: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadAttachmentReq {
    pub name: String,
    pub mime: String,
    pub base64: String,
    #[serde(default = "default_user_source")]
    pub source: String,
}

fn default_user_source() -> String {
    "user".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryResponse {
    pub private_files: Vec<Attachment>,
    pub bot_files: Vec<Attachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Routine {
    pub id: String,
    pub bot_id: String,
    pub title: String,
    pub schedule_label: String,
    pub prompt: String,
    pub enabled: bool,
    pub interval_minutes: i64,
    pub last_run_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateRoutineReq {
    pub title: String,
    pub schedule_label: String,
    pub prompt: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_interval")]
    pub interval_minutes: i64,
}

fn default_true() -> bool {
    true
}

fn default_interval() -> i64 {
    1440
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateRoutineReq {
    pub title: Option<String>,
    pub schedule_label: Option<String>,
    pub prompt: Option<String>,
    pub enabled: Option<bool>,
    pub interval_minutes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skill {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateSkillReq {
    pub name: String,
    pub description: String,
    pub instructions: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSkillReq {
    pub name: Option<String>,
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Connector {
    pub id: String,
    pub bot_id: Option<String>,
    pub app_id: String,
    pub name: String,
    pub subtitle: String,
    pub category: String,
    pub icon_key: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddBotConnectorReq {
    pub app_id: String,
    pub name: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub icon_key: String,
}

fn default_category() -> String {
    "Productivity".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEntry {
    pub id: String,
    pub bot_id: Option<String>,
    pub label: String,
    pub url: String,
    pub username: String,
    pub password: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateVaultReq {
    pub bot_id: Option<String>,
    pub label: String,
    #[serde(default)]
    pub url: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub user_name: String,
    pub user_email: String,
    pub user_initials: String,
    pub theme: String,
    pub accent: String,
    pub language: String,
    pub spellcheck: bool,
    pub send_with_cmd_enter: bool,
    pub microphone: String,
    pub hardware_acceleration: bool,
    pub execution_mode: String,
    pub route_traffic: bool,
    pub read_texts: bool,
    pub send_texts: bool,
    pub provider: String, // "local_smart" | "xai" | "openai" | "anthropic" | "ollama"
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    pub weekly_usage_pct: i64,
    pub messages_sent: i64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            user_name: "Leon Dixon".to_string(),
            user_email: "leon@clankers.local".to_string(),
            user_initials: "LD".to_string(),
            theme: "Follow system".to_string(),
            accent: "Bot color".to_string(),
            language: "Follow system".to_string(),
            spellcheck: true,
            send_with_cmd_enter: false,
            microphone: "System default".to_string(),
            hardware_acceleration: true,
            execution_mode: "Ask every time".to_string(),
            route_traffic: true,
            read_texts: false,
            send_texts: false,
            provider: "local_smart".to_string(),
            model: "grok-3-mini".to_string(),
            api_key: String::new(),
            base_url: String::new(),
            weekly_usage_pct: 1,
            messages_sent: 4,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PatchSettingsReq {
    pub user_name: Option<String>,
    pub user_email: Option<String>,
    pub user_initials: Option<String>,
    pub theme: Option<String>,
    pub accent: Option<String>,
    pub language: Option<String>,
    pub spellcheck: Option<bool>,
    pub send_with_cmd_enter: Option<bool>,
    pub microphone: Option<String>,
    pub hardware_acceleration: Option<bool>,
    pub execution_mode: Option<String>,
    pub route_traffic: Option<bool>,
    pub read_texts: Option<bool>,
    pub send_texts: Option<bool>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchMessageHit {
    pub message_id: String,
    pub bot_id: String,
    pub bot_name: String,
    pub bot_shape: String,
    pub bot_color: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResults {
    pub bots: Vec<Bot>,
    pub messages: Vec<SearchMessageHit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    UserMessage { message: Message },
    Thinking {},
    Delta { text: String },
    Done { message: Message, bot: Bot },
    Card { message: Message, bot: Bot },
    Error { error: String },
}
