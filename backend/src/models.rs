use serde::{Deserialize, Deserializer, Serialize};

fn default_bot_role() -> String {
    "specialist".to_string()
}

pub fn default_computer_target() -> String {
    "local".to_string()
}

pub fn normalize_computer_target(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cloud" | "remote" => "cloud".to_string(),
        _ => "local".to_string(),
    }
}

pub fn default_cloud_computer_provider() -> String {
    "none".to_string()
}

pub fn normalize_cloud_computer_provider(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "gcp_vm" | "gcp" => "gcp_vm".to_string(),
        "remote_host" | "remote" | "home_mac" => "remote_host".to_string(),
        _ => "none".to_string(),
    }
}

pub fn default_cloud_gcp_zone() -> String {
    "us-central1-a".to_string()
}

pub fn default_cloud_gcp_instance() -> String {
    "clankers-cloud-vm".to_string()
}

pub fn default_cloud_gcp_machine_type() -> String {
    "e2-standard-2".to_string()
}

pub fn default_cloud_auto_sleep_mins() -> i64 {
    30
}

pub fn default_cloud_monthly_budget_usd() -> f64 {
    40.0
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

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
    #[serde(default = "default_bot_role")]
    pub role: String, // "specialist"
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub antigravity_model: Option<String>,
    #[serde(default = "default_computer_target")]
    pub computer_target: String, // "local" | "cloud"
    #[serde(default)]
    pub code_dir: Option<String>,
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
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub antigravity_model: Option<String>,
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
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub section: Option<Option<String>>,
    pub hidden: Option<bool>,
    pub unread_count: Option<i64>,
    pub voice: Option<String>,
    pub voice_speed: Option<String>,
    pub language: Option<String>,
    pub computer_status: Option<String>,
    pub role: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub provider: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub model: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub working_dir: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub antigravity_model: Option<Option<String>>,
    pub computer_target: Option<String>,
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
pub struct ThreadRef {
    pub thread_id: String,
    pub slug: String,
    pub title: String,
    pub topic: String,
    pub participant_ids: Vec<String>,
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
    #[serde(default)]
    pub thread_ref: Option<ThreadRef>,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendMessageReq {
    pub content: String,
    pub reply_to_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub model_override: Option<String>,
    #[serde(default)]
    pub skill_ids: Vec<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSkill {
    #[serde(flatten)]
    pub skill: Skill,
    pub bot_name: String,
}

fn default_trigger_interval() -> i64 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BotTrigger {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub kind: String, // "loop" | "webhook" | "query"
    pub enabled: bool,
    pub prompt_template: String,
    pub interval_minutes: i64,
    pub has_secret: bool,
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub query_type: Option<String>, // "http" | "linear" | "shell"
    #[serde(default)]
    pub query_config: serde_json::Value,
    #[serde(default)]
    pub only_on_change: bool,
    #[serde(default)]
    pub last_query_hash: Option<String>,
    #[serde(default)]
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateBotTriggerReq {
    pub name: String,
    pub kind: String, // "loop" | "webhook" | "query"
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub prompt_template: String,
    #[serde(default = "default_trigger_interval")]
    pub interval_minutes: i64,
    #[serde(default)]
    pub webhook_secret: Option<String>,
    #[serde(default)]
    pub query_type: Option<String>,
    #[serde(default)]
    pub query_config: Option<serde_json::Value>,
    #[serde(default)]
    pub only_on_change: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateBotTriggerReq {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub prompt_template: Option<String>,
    #[serde(default)]
    pub interval_minutes: Option<i64>,
    #[serde(default)]
    pub webhook_secret: Option<Option<String>>,
    #[serde(default)]
    pub query_type: Option<Option<String>>,
    #[serde(default)]
    pub query_config: Option<serde_json::Value>,
    #[serde(default)]
    pub only_on_change: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BotJobRun {
    pub id: String,
    pub bot_id: String,
    #[serde(default)]
    pub trigger_id: Option<String>,
    #[serde(default)]
    pub trigger_name: String,
    #[serde(default)]
    pub trigger_kind: String, // "loop" | "webhook" | "query" | "manual"
    pub status: String,       // "running" | "completed" | "failed"
    #[serde(default)]
    pub input_preview: String,
    #[serde(default)]
    pub output_preview: String,
    #[serde(default)]
    pub error: Option<String>,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub duration_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BotCodeFileEntry {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BotCodeTreeResponse {
    pub bot_id: String,
    pub code_dir: String,
    pub files: Vec<BotCodeFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BotCodeFileContentResponse {
    pub rel_path: String,
    pub abs_path: String,
    pub content: String,
    pub size: u64,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BotCodeExecResponse {
    pub ok: bool,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: i64,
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
    #[serde(default)]
    pub has_credentials: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatchConnectorCredentialsReq {
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub config_json: Option<String>,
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

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PatchVaultReq {
    pub label: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub url: Option<String>,
}

fn default_antigravity_cli_path() -> String {
    "agy".to_string()
}

fn default_antigravity_model() -> String {
    "neon".to_string()
}

fn default_antigravity_permission_mode() -> String {
    "default".to_string()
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

fn default_claude_permission_mode() -> String {
    "default".to_string()
}

pub fn default_gemini_teach_model() -> String {
    "gemini-2.5-pro".to_string()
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
    pub weekly_usage_pct: i64,
    pub messages_sent: i64,
    #[serde(default = "default_antigravity_cli_path")]
    pub antigravity_cli_path: String,
    #[serde(default = "default_antigravity_model")]
    pub antigravity_model: String, // "neon" | "hydrogen" | live ACP model ID
    #[serde(default)]
    pub antigravity_agent: String,
    #[serde(default)]
    pub antigravity_minimal_customizations: bool,
    #[serde(default)]
    pub antigravity_working_dir: String,
    #[serde(default = "default_antigravity_permission_mode")]
    pub antigravity_permission_mode: String, // "default" | "accept-edits" | "auto" | "plan" | "bypass"
    #[serde(default)]
    pub claude_cli_path: String,
    #[serde(default)]
    pub claude_model: String, // "" (CLI default) | "sonnet" | "opus" | "haiku" | full model ID
    #[serde(default = "default_claude_permission_mode")]
    pub claude_permission_mode: String, // "default" | "acceptEdits" | "auto" | "plan" | "dontAsk" | "bypassPermissions"
    #[serde(default)]
    pub claude_minimal_mode: bool,
    #[serde(default = "default_cloud_computer_provider")]
    pub cloud_computer_provider: String, // "none" | "gcp_vm" | "remote_host"
    #[serde(default)]
    pub cloud_computer_url: String,
    #[serde(default)]
    pub cloud_computer_token: String,
    #[serde(default)]
    pub cloud_gcp_project: String,
    #[serde(default = "default_cloud_gcp_zone")]
    pub cloud_gcp_zone: String,
    #[serde(default = "default_cloud_gcp_instance")]
    pub cloud_gcp_instance: String,
    #[serde(default = "default_cloud_gcp_machine_type")]
    pub cloud_gcp_machine_type: String,
    #[serde(default = "default_cloud_auto_sleep_mins")]
    pub cloud_auto_sleep_mins: i64,
    #[serde(default = "default_cloud_monthly_budget_usd")]
    pub cloud_monthly_budget_usd: f64,
    #[serde(default)]
    pub gemini_api_key: String,
    #[serde(default = "default_gemini_teach_model")]
    pub gemini_teach_model: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            user_name: "Local User".to_string(),
            user_email: "user@clankers.local".to_string(),
            user_initials: "LU".to_string(),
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
            weekly_usage_pct: 0,
            messages_sent: 0,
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
            cloud_computer_provider: default_cloud_computer_provider(),
            cloud_computer_url: String::new(),
            cloud_computer_token: String::new(),
            cloud_gcp_project: String::new(),
            cloud_gcp_zone: default_cloud_gcp_zone(),
            cloud_gcp_instance: default_cloud_gcp_instance(),
            cloud_gcp_machine_type: default_cloud_gcp_machine_type(),
            cloud_auto_sleep_mins: default_cloud_auto_sleep_mins(),
            cloud_monthly_budget_usd: default_cloud_monthly_budget_usd(),
            gemini_api_key: String::new(),
            gemini_teach_model: default_gemini_teach_model(),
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
    pub cloud_computer_provider: Option<String>,
    pub cloud_computer_url: Option<String>,
    pub cloud_computer_token: Option<String>,
    pub cloud_gcp_project: Option<String>,
    pub cloud_gcp_zone: Option<String>,
    pub cloud_gcp_instance: Option<String>,
    pub cloud_gcp_machine_type: Option<String>,
    pub cloud_auto_sleep_mins: Option<i64>,
    pub cloud_monthly_budget_usd: Option<f64>,
    pub gemini_api_key: Option<String>,
    pub gemini_teach_model: Option<String>,
}

// Integration DTOs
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
    pub integration: String, // "antigravity" | "claude_code"
}

// Thread DTOs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadParticipant {
    pub bot_id: String,
    pub name: String,
    pub shape: String,
    pub color: String,
    pub role: String,
    pub provider: Option<String>,
    pub is_lead: bool,
    pub joined_at: String,
}

fn default_execution_mode() -> String {
    "orchestrated".to_string()
}

fn default_decision_category() -> String {
    "product".to_string()
}

fn default_goal_version() -> u32 {
    1
}

fn default_workflow_task_status() -> String {
    "pending".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorkflowTask {
    pub id: String,
    pub title: String,
    #[serde(default = "default_workflow_task_status")]
    pub status: String, // "pending" | "in_progress" | "done" | "needs_input" | "failed"
    #[serde(default)]
    pub owner_bot_id: Option<String>,
    #[serde(default)]
    pub owner_bot_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SwarmTrack {
    pub title: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub model_tier: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SwarmSuggestion {
    #[serde(default)]
    pub recommended: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub tracks: Vec<SwarmTrack>,
    #[serde(default)]
    pub dismissed: bool,
    #[serde(default)]
    pub accepted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ThreadWorkflow {
    pub stage: String, // "intake" | "grilling" | "spec_review" | "implementing" | "done"
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub context_summary: String,
    #[serde(default)]
    pub difficulty: String, // "simple" | "moderate" | "complex"
    #[serde(default)]
    pub risk: String, // "low" | "medium" | "high"
    #[serde(default)]
    pub needs_grill: bool,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub recommended_team_id: Option<String>,
    #[serde(default)]
    pub recommended_team_name: Option<String>,
    #[serde(default)]
    pub recommended_bot_ids: Vec<String>,
    #[serde(default)]
    pub recommended_bot_names: Vec<String>,
    #[serde(default)]
    pub team_applied: bool,
    #[serde(default)]
    pub spec_markdown: String,
    #[serde(default)]
    pub spec_message_id: Option<String>,
    #[serde(default)]
    pub spec_approved_at: Option<String>,
    #[serde(default = "default_goal_version")]
    pub goal_version: u32,
    #[serde(default)]
    pub last_refined_note: Option<String>,
    #[serde(default)]
    pub last_refined_section: Option<String>,
    #[serde(default)]
    pub last_refined_at: Option<String>,
    #[serde(default)]
    pub product_promoted_at: Option<String>,
    #[serde(default)]
    pub technical_promoted_at: Option<String>,
    #[serde(default)]
    pub auto_thread_title: Option<String>,
    #[serde(default)]
    pub tasks: Vec<WorkflowTask>,
    #[serde(default)]
    pub swarm_suggestion: Option<SwarmSuggestion>,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub slug: String,
    pub topic: String,
    pub status: String, // "active" | "archived"
    pub created_by_bot_id: Option<String>,
    pub origin_message_id: Option<String>,
    pub pinned: bool,
    pub unread_count: i64,
    pub last_message_preview: String,
    pub last_message_at: String,
    pub created_at: String,
    pub updated_at: String,
    pub participants: Vec<ThreadParticipant>,
    #[serde(default)]
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub parent_message_id: Option<String>,
    #[serde(default)]
    pub side_thread_count: i64,
    #[serde(default)]
    pub message_count: i64,
    #[serde(default)]
    pub decision_id: Option<String>,
    #[serde(default)]
    pub decision_count: i64,
    #[serde(default)]
    pub open_decision_count: i64,
    #[serde(default = "default_execution_mode")]
    pub execution_mode: String,
    #[serde(default)]
    pub acp_working_dir: Option<String>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    #[serde(default)]
    pub worktree_base_repo: Option<String>,
    #[serde(default)]
    pub workflow: Option<ThreadWorkflow>,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub linear_issue_id: Option<String>,
    #[serde(default)]
    pub linear_issue_identifier: Option<String>,
    #[serde(default)]
    pub linear_issue_url: Option<String>,
    #[serde(default)]
    pub linear_team_id: Option<String>,
    #[serde(default)]
    pub linear_project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ThreadWorktreeStatus {
    pub active: bool,
    pub worktree_path: Option<String>,
    pub display_path: Option<String>,
    pub branch: Option<String>,
    pub base_repo: Option<String>,
    pub base_branch: Option<String>,
    pub ahead_count: usize,
    pub dirty_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MergeWorktreeResponse {
    pub ok: bool,
    pub message: String,
    pub merged_branch: String,
    pub base_branch: String,
    pub status: ThreadWorktreeStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadMessage {
    pub id: String,
    pub thread_id: String,
    pub sender_type: String, // "user" | "bot" | "system"
    pub sender_bot_id: Option<String>,
    pub sender_name: String,
    pub sender_shape: Option<String>,
    pub sender_color: Option<String>,
    pub sender_provider: Option<String>,
    pub content: String,
    pub reply_to_id: Option<String>,
    pub mentions: Vec<String>,
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<Reaction>,
    pub metadata: Option<serde_json::Value>,
    pub request_id: String,
    pub created_at: String,
    #[serde(default)]
    pub side_thread_id: Option<String>,
    #[serde(default)]
    pub side_thread_reply_count: i64,
    #[serde(default)]
    pub decision_count: i64,
    #[serde(default)]
    pub open_decision_count: i64,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadDecision {
    pub id: String,
    pub thread_id: String,
    pub side_thread_id: Option<String>,
    pub source_message_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub status: String, // "open" | "resolved"
    pub resolution: String,
    pub sub_thread_id: Option<String>,
    #[serde(default)]
    pub message_count: i64,
    #[serde(default = "default_decision_category")]
    pub category: String, // "product" | "technical"
    #[serde(default)]
    pub refines_layer: Option<String>, // "goal" | "product" | "technical"
    #[serde(default)]
    pub refines_section: Option<String>,
    #[serde(default)]
    pub proposed_change: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CreateDecisionReq {
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub side_thread_id: Option<String>,
    pub source_message_id: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub refines_layer: Option<String>,
    #[serde(default)]
    pub refines_section: Option<String>,
    #[serde(default)]
    pub proposed_change: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateDecisionReq {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub status: Option<String>,
    pub resolution: Option<String>,
    pub post_to_main: Option<bool>,
    pub category: Option<String>,
    pub refines_layer: Option<String>,
    pub refines_section: Option<String>,
    pub proposed_change: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateThreadReq {
    pub title: String,
    pub slug: Option<String>,
    pub topic: Option<String>,
    #[serde(default)]
    pub participant_ids: Vec<String>,
    #[serde(default)]
    pub team_ids: Vec<String>,
    #[serde(default)]
    pub project_ids: Vec<String>,
    pub created_by_bot_id: Option<String>,
    pub origin_message_id: Option<String>,
    pub initial_message: Option<String>,
    #[serde(default)]
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub parent_message_id: Option<String>,
    #[allow(dead_code)]
    #[serde(default)]
    pub execution_mode: Option<String>,
    #[serde(default)]
    pub acp_working_dir: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CreateSideThreadReq {
    pub title: Option<String>,
    pub topic: Option<String>,
    pub parent_message_id: Option<String>,
    #[serde(default)]
    pub participant_ids: Vec<String>,
    pub initial_message: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PostDecisionReq {
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateThreadReq {
    pub title: Option<String>,
    pub slug: Option<String>,
    pub topic: Option<String>,
    pub status: Option<String>,
    pub pinned: Option<bool>,
    pub unread_count: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateThreadWorkflowReq {
    pub stage: Option<String>,
    pub goal: Option<String>,
    pub context_summary: Option<String>,
    pub difficulty: Option<String>,
    pub risk: Option<String>,
    pub needs_grill: Option<bool>,
    pub rationale: Option<String>,
    #[allow(dead_code)]
    pub recommended_team_id: Option<String>,
    #[allow(dead_code)]
    pub recommended_team_name: Option<String>,
    #[allow(dead_code)]
    pub recommended_bot_ids: Option<Vec<String>>,
    #[allow(dead_code)]
    pub recommended_bot_names: Option<Vec<String>>,
    #[allow(dead_code)]
    pub team_applied: Option<bool>,
    pub spec_markdown: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ApproveSpecReq {
    pub spec_markdown: Option<String>,
    #[allow(dead_code)]
    pub apply_recommended_team: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RequestSpecChangesReq {
    pub feedback: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddParticipantReq {
    pub bot_id: String,
    #[serde(default)]
    pub is_lead: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContextRef {
    pub kind: String, // "project" | "chat" | "ticket" | "person"
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendThreadMessageReq {
    pub content: String,
    pub reply_to_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    #[allow(dead_code)]
    pub target_bot_ids: Vec<String>,
    #[serde(default)]
    pub context_refs: Vec<ContextRef>,
    #[serde(default)]
    pub model_override: Option<String>,
    #[serde(default)]
    pub skill_ids: Vec<String>,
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
pub struct SearchThreadMessageHit {
    pub message_id: String,
    pub thread_id: String,
    pub thread_title: String,
    pub thread_slug: String,
    pub sender_name: String,
    pub snippet: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResults {
    pub bots: Vec<Bot>,
    pub messages: Vec<SearchMessageHit>,
    #[serde(default)]
    pub threads: Vec<Thread>,
    #[serde(default)]
    pub thread_messages: Vec<SearchThreadMessageHit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    UserMessage { message: Message },
    Thinking {},
    Delta { text: String },
    #[allow(dead_code)]
    ThreadCreated { thread: Thread },
    ArtifactCreated { artifact: Artifact, auto_open: bool },
    Done { message: Message, bot: Bot },
    Card { message: Message, bot: Bot },
    Error { error: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingBot {
    pub id: String,
    pub bot_id: Option<String>,
    pub name: String,
    pub shape: String,
    pub color: String,
    pub provider: Option<String>,
    pub status: String, // "working" | "waiting"
    #[serde(default)]
    pub activity: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ThreadStreamEvent {
    UserMessage {
        message: ThreadMessage,
    },
    SystemMessage {
        message: ThreadMessage,
    },
    #[allow(dead_code)]
    ParticipantAdded {
        participant: ThreadParticipant,
        thread: Thread,
    },
    BotThinking {
        bot_id: String,
        bot_name: String,
        bot_shape: String,
        bot_color: String,
        bot_provider: Option<String>,
    },
    WorkingBotsUpdated {
        thread_id: String,
        bots: Vec<WorkingBot>,
    },
    BotDelta {
        bot_id: String,
        text: String,
    },
    BotDone {
        message: ThreadMessage,
        thread: Thread,
    },
    MessageUpdated {
        message: ThreadMessage,
    },
    DecisionsUpdated {
        thread_id: String,
        decisions: Vec<ThreadDecision>,
    },
    WorkflowUpdated {
        thread: Thread,
    },
    Error {
        bot_id: Option<String>,
        error: String,
    },
    ArtifactCreated {
        artifact: Artifact,
        auto_open: bool,
    },
    ParentOutcomePosted {
        message: ThreadMessage,
        thread: Thread,
    },
    StreamComplete {
        thread: Thread,
    },
}

fn default_member_role() -> String {
    "member".to_string()
}

// ============================================================================
// Bot Computer Sandbox DTOs
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerLog {
    pub id: String,
    pub bot_id: String,
    pub command: String,
    pub working_dir: String,
    pub status: String, // "pending_approval" | "running" | "completed" | "failed" | "rejected"
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerFileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerStateResponse {
    pub bot_id: String,
    pub status: String,
    pub working_dir: String,
    pub execution_mode: String,
    pub logs: Vec<ComputerLog>,
    pub files: Vec<ComputerFileEntry>,
    pub pending_count: usize,
    #[serde(default = "default_computer_target")]
    pub target: String, // "local" | "cloud"
    #[serde(default)]
    pub cloud_provider: Option<String>,
    #[serde(default)]
    pub cloud_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudUsageSession {
    pub id: String,
    pub started_at: String,
    pub stopped_at: Option<String>,
    pub provider: String,
    pub machine_type: String,
    pub hourly_rate_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudUsageSummary {
    pub month_hours: f64,
    pub estimated_cost_usd: f64,
    pub budget_usd: f64,
    pub remaining_usd: f64,
    pub hourly_rate_usd: f64,
    pub active_since: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudHostInfo {
    pub host: String,
    pub platform: String,
    pub uptime_secs: u64,
    pub idle_secs: u64,
    pub playwright_available: bool,
    pub auto_sleep_mins: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudComputerStatusResponse {
    pub provider: String, // "none" | "gcp_vm" | "remote_host"
    pub state: String,    // "unconfigured" | "asleep" | "awake" | "unreachable"
    pub gcloud_installed: bool,
    pub gcloud_account: Option<String>,
    pub vm_status: Option<String>,
    pub vm_external_ip: Option<String>,
    pub host_info: Option<CloudHostInfo>,
    pub provision_command: String,
    pub remote_launch_command: String,
    pub usage: CloudUsageSummary,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloudTestResponse {
    pub ok: bool,
    pub message: String,
    pub host_info: Option<CloudHostInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExecComputerReq {
    pub command: String,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

// ============================================================================
// Bot Members & Teach Task DTOs
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotMember {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub email: String,
    pub role: String, // "member" | "manager"
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateBotMemberReq {
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default = "default_member_role")]
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TeachTaskReq {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub steps: Vec<String>,
    #[serde(default)]
    pub create_routine: bool,
    #[serde(default)]
    pub schedule_label: Option<String>,
    #[serde(default)]
    pub interval_minutes: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeachTaskResponse {
    pub skill: Skill,
    pub routine: Option<Routine>,
}

// ============================================================================
// macOS Native Apps Bridge DTOs
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacAppStatus {
    pub app_id: String,
    pub name: String,
    pub connected: bool,
    pub supported: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MacQueryReq {
    pub app: String,
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacQueryResponse {
    pub ok: bool,
    pub app: String,
    pub items: Vec<String>,
    pub detail: String,
}

// ============================================================================
// Live Updates & Message Regeneration DTOs
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadThinkingBotSnapshot {
    pub bot_id: String,
    pub bot_name: String,
    pub bot_shape: String,
    pub bot_color: String,
    pub bot_provider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRunRecord {
    pub id: String,
    pub scope_type: String, // "thread" | "bot"
    pub scope_id: String,
    pub status: String, // "running" | "completed" | "cancelled" | "failed"
    pub trigger_message_id: Option<String>,
    pub state_json: String,
    pub active_bot_id: Option<String>,
    pub active_bot_name: Option<String>,
    pub active_activity: Option<String>,
    pub partial_output: String,
    pub attempt_count: i64,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveRunSummary {
    pub id: String,
    pub scope_type: String, // "thread" | "bot"
    pub scope_id: String,
    pub status: String,
    pub trigger_message_id: Option<String>,
    pub active_bot_id: Option<String>,
    pub active_bot_name: Option<String>,
    pub active_activity: Option<String>,
    pub working_bots: Vec<WorkingBot>,
    pub thinking_bot: Option<ThreadThinkingBotSnapshot>,
    pub streaming_text: String,
    pub attempt_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionCardItem {
    pub id: String,
    pub kind: String, // "decision" | "status" | "outcome"
    pub thread_id: String,
    pub thread_slug: String,
    pub thread_title: String,
    #[serde(default)]
    pub decision_id: Option<String>,
    #[serde(default)]
    pub message_id: Option<String>,
    #[serde(default)]
    pub sub_thread_id: Option<String>,
    #[serde(default)]
    pub side_thread_id: Option<String>,
    pub title: String,
    pub content: String,
    pub status: String,
    pub resolved: bool,
    pub resolution: String,
    pub reply_count: i64,
    #[serde(default)]
    pub sender_bot_id: Option<String>,
    pub sender_name: String,
    #[serde(default)]
    pub sender_shape: Option<String>,
    #[serde(default)]
    pub sender_color: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTaskItem {
    pub id: String,
    pub bot_id: String,
    pub thread_id: String,
    pub thread_slug: String,
    pub thread_title: String,
    pub status: String, // "in_progress" | "needs_input" | "done" | "failed"
    pub title: String,
    pub summary: String,
    pub detail: String,
    #[serde(default)]
    pub decision_id: Option<String>,
    #[serde(default)]
    pub message_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdatesResponse {
    pub server_time: String,
    pub updated_bots: Vec<Bot>,
    pub updated_threads: Vec<Thread>,
    pub pending_approvals: usize,
    #[serde(default)]
    pub active_runs: Vec<ActiveRunSummary>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RegenerateMessageReq {
    #[serde(default)]
    pub message_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatchMessageReq {
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatchBotMemberReq {
    pub role: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ComputerStatusReq {
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComputerFileResponse {
    pub path: String,
    pub content: String,
    pub truncated: bool,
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

// ============================================================================
// ============================================================================
// Projects DTOs
// ============================================================================

fn default_project_color() -> String {
    "#1884fc".to_string()
}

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

#[derive(Debug, Clone, Deserialize)]
pub struct AddThreadProjectReq {
    pub project_id: String,
}

// ============================================================================
// Teams DTOs
// ============================================================================

fn default_team_color() -> String {
    "#1884fc".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMember {
    pub bot_id: String,
    pub name: String,
    pub shape: String,
    pub color: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub members: Vec<TeamMember>,
    #[serde(default)]
    pub projects: Vec<Project>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTeamReq {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_team_color")]
    pub color: String,
    #[serde(default)]
    pub bot_ids: Vec<String>,
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub workspace_path: Option<String>,
    #[serde(default = "default_true")]
    pub auto_create_workspace: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateTeamReq {
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub bot_ids: Option<Vec<String>>,
    pub project_ids: Option<Vec<String>>,
}

// ============================================================================
// Artifacts & Workspace Viewer DTOs
// ============================================================================

fn default_artifact_scope_type() -> String {
    "global".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub id: String,
    pub scope_type: String, // "thread" | "bot" | "global"
    pub scope_id: Option<String>,
    pub message_id: Option<String>,
    pub created_by_bot_id: Option<String>,
    pub title: String,
    pub kind: String, // "website" | "markdown" | "html" | "svg" | "code" | "json" | "text" | "file"
    pub source_type: String, // "url" | "inline" | "file" | "directory" | "attachment"
    pub url: Option<String>,
    pub file_path: Option<String>,
    pub content: Option<String>,
    pub language: Option<String>,
    pub preview_token: String,
    #[serde(default)]
    pub preview_url: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub file_size: Option<u64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateArtifactReq {
    #[serde(default = "default_artifact_scope_type")]
    pub scope_type: String,
    #[serde(default)]
    pub scope_id: Option<String>,
    #[serde(default)]
    pub message_id: Option<String>,
    #[serde(default)]
    pub created_by_bot_id: Option<String>,
    pub title: String,
    pub kind: String,
    pub source_type: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceRootInfo {
    pub label: String,
    pub path: String,
    pub source: String, // "project" | "bot_working_dir" | "acp_working_dir"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFileEntry {
    pub name: String,
    pub path: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size: u64,
    #[serde(default)]
    pub has_index_html: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceFilesResponse {
    pub roots: Vec<WorkspaceRootInfo>,
    pub active_root: Option<String>,
    pub subpath: String,
    pub entries: Vec<WorkspaceFileEntry>,
}

// ============================================================================
// Linear Integration DTOs
// ============================================================================

fn default_linear_model() -> String {
    "neon".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinearRepoMapping {
    pub id: String,
    pub linear_scope_type: String, // "team" | "project"
    pub linear_scope_id: String,
    pub linear_scope_name: String,
    pub project_id: Option<String>,
    pub repo_path: String,
    pub clankers_team_id: Option<String>,
    #[serde(default = "default_linear_model")]
    pub default_model: String, // "neon" | "hydrogen"
    #[serde(default = "default_true")]
    pub auto_sync_status: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertLinearRepoMappingReq {
    pub linear_scope_type: String, // "team" | "project"
    pub linear_scope_id: String,
    #[serde(default)]
    pub linear_scope_name: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub repo_path: String,
    #[serde(default)]
    pub clankers_team_id: Option<String>,
    #[serde(default = "default_linear_model")]
    pub default_model: String,
    #[serde(default = "default_true")]
    pub auto_sync_status: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearAwaitingInput {
    pub id: String,
    pub thread_id: String,
    pub linear_issue_id: String,
    #[serde(default)]
    pub linear_issue_identifier: String,
    #[serde(default)]
    pub question_comment_id: Option<String>,
    pub question_body: String,
    #[serde(default)]
    pub mentioned_users: Vec<String>,
    pub status: String, // "waiting" | "answered" | "cancelled"
    #[serde(default)]
    pub response_comment_id: Option<String>,
    #[serde(default)]
    pub response_author: Option<String>,
    #[serde(default)]
    pub response_body: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub answered_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinearWebhookConfig {
    pub endpoint_path: String,
    pub local_url: String,
    pub has_secret: bool,
    pub active_waiting_count: usize,
}
