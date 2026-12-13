use serde::{Deserialize, Serialize};

fn default_user_name() -> String {
    "Local User".to_string()
}

fn default_theme() -> String {
    "Follow system".to_string()
}

fn default_accent() -> String {
    "Indigo".to_string()
}

fn default_execution_mode() -> String {
    "Ask every time".to_string()
}

fn default_antigravity_cli_path() -> String {
    String::new()
}

fn default_antigravity_model() -> String {
    "neon".to_string()
}

fn default_antigravity_permission_mode() -> String {
    "default".to_string()
}

fn default_claude_permission_mode() -> String {
    "default".to_string()
}

fn default_project_color() -> String {
    "#1884fc".to_string()
}

pub fn normalize_claude_permission_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "acceptedits" | "accept-edits" | "accept_edits" => "acceptEdits".to_string(),
        "auto" => "auto".to_string(),
        "plan" => "plan".to_string(),
        "dontask" | "dont-ask" | "dont_ask" => "dontAsk".to_string(),
        "bypasspermissions" | "bypass" | "bypass-permissions" => "bypassPermissions".to_string(),
        _ => "default".to_string(),
    }
}

pub fn normalize_antigravity_permission_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "accept-edits" | "acceptedits" | "accept_edits" => "accept-edits".to_string(),
        "auto" => "auto".to_string(),
        "plan" => "plan".to_string(),
        "bypass" | "dontask" | "dont_ask" | "dangerously-skip-permissions" => "bypass".to_string(),
        _ => "default".to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_user_name")]
    pub user_name: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_accent")]
    pub accent: String,
    #[serde(default)]
    pub send_with_cmd_enter: bool,
    #[serde(default = "default_execution_mode")]
    pub execution_mode: String,
    #[serde(default = "default_antigravity_cli_path")]
    pub antigravity_cli_path: String,
    #[serde(default = "default_antigravity_model")]
    pub antigravity_model: String,
    #[serde(default)]
    pub antigravity_agent: String,
    #[serde(default)]
    pub antigravity_minimal_customizations: bool,
    #[serde(default)]
    pub antigravity_working_dir: String,
    #[serde(default = "default_antigravity_permission_mode")]
    pub antigravity_permission_mode: String,
    #[serde(default)]
    pub claude_cli_path: String,
    #[serde(default)]
    pub claude_model: String,
    #[serde(default = "default_claude_permission_mode")]
    pub claude_permission_mode: String,
    #[serde(default)]
    pub claude_minimal_mode: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            user_name: default_user_name(),
            theme: default_theme(),
            accent: default_accent(),
            send_with_cmd_enter: false,
            execution_mode: default_execution_mode(),
            antigravity_cli_path: default_antigravity_cli_path(),
            antigravity_model: default_antigravity_model(),
            antigravity_agent: String::new(),
            antigravity_minimal_customizations: false,
            antigravity_working_dir: String::new(),
            antigravity_permission_mode: default_antigravity_permission_mode(),
            claude_cli_path: String::new(),
            claude_model: String::new(),
            claude_permission_mode: default_claude_permission_mode(),
            claude_minimal_mode: false,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PatchSettingsReq {
    pub user_name: Option<String>,
    pub theme: Option<String>,
    pub accent: Option<String>,
    pub send_with_cmd_enter: Option<bool>,
    pub execution_mode: Option<String>,
    pub antigravity_cli_path: Option<String>,
    pub antigravity_model: Option<String>,
    pub antigravity_agent: Option<String>,
    pub antigravity_minimal_customizations: Option<bool>,
    pub antigravity_working_dir: Option<String>,
    pub antigravity_permission_mode: Option<String>,
    pub claude_cli_path: Option<String>,
    pub claude_model: Option<String>,
    pub claude_permission_mode: Option<String>,
    pub claude_minimal_mode: Option<bool>,
}

// ============================================================================
// Chats, Messages & Attachments
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub model: String,
    pub project_id: Option<String>,
    pub pinned: bool,
    pub last_message_preview: String,
    pub last_message_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CreateChatReq {
    pub title: Option<String>,
    pub model: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateChatReq {
    pub title: Option<String>,
    pub model: Option<String>,
    /// Pass `Some("")` to clear `project_id` to `None`.
    pub project_id: Option<String>,
    pub pinned: Option<bool>,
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
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadAttachmentReq {
    pub name: String,
    pub mime: String,
    pub base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub chat_id: String,
    pub role: String, // "user" | "assistant"
    pub content: String,
    pub model: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendChatMessageReq {
    #[serde(default)]
    pub content: String,
    pub model: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatchMessageReq {
    pub content: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RegenerateReq {
    pub model: Option<String>,
}

// ============================================================================
// Projects (Local Repo Folders)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub path: String,
    pub color: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateProjectReq {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default = "default_project_color")]
    pub color: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateProjectReq {
    pub name: Option<String>,
    pub description: Option<String>,
    pub path: Option<String>,
    pub color: Option<String>,
}

// ============================================================================
// Search
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchChatHit {
    pub id: String,
    pub title: String,
    pub project_id: Option<String>,
    pub last_message_preview: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchMessageHit {
    pub id: String,
    pub chat_id: String,
    pub chat_title: String,
    pub role: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResults {
    pub chats: Vec<SearchChatHit>,
    pub messages: Vec<SearchMessageHit>,
}

// ============================================================================
// Integrations DTOs (used by integrations.rs)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationCheck {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub active_transport: String,
    pub version: Option<String>,
    pub detail: String,
    pub binary_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationsStatusResponse {
    pub antigravity: IntegrationCheck,
    pub claude_code: IntegrationCheck,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TestIntegrationReq {
    pub integration: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderModelOption {
    pub id: String,
    pub name: String,
    pub provider: String,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderModelsGroup {
    pub provider: String,
    pub available: bool,
    pub source: String,
    pub current_model_id: Option<String>,
    pub models: Vec<ProviderModelOption>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationsModelsResponse {
    pub antigravity: ProviderModelsGroup,
    pub claude_code: ProviderModelsGroup,
    pub fetched_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntigravityQuotaBucket {
    pub id: String,
    pub name: String,
    pub window: String,
    pub remaining_fraction: f64,
    pub remaining_pct: f64,
    pub used_pct: f64,
    pub reset_time: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntigravityQuotaGroup {
    pub name: String,
    pub description: Option<String>,
    pub buckets: Vec<AntigravityQuotaBucket>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AntigravityUsageResponse {
    pub available: bool,
    pub description: Option<String>,
    pub groups: Vec<AntigravityQuotaGroup>,
    pub fetched_at: String,
    pub error: Option<String>,
}
