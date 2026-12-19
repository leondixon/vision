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

fn default_acp_permission_mode() -> String {
    "default".to_string()
}

fn default_agent_id() -> String {
    "agy".to_string()
}

fn default_orchestration_main_agent() -> String {
    "agy".to_string()
}

fn default_orchestration_main_model() -> String {
    "gemini-4-neon-high".to_string()
}

fn default_orchestration_sub_agent() -> String {
    "agy".to_string()
}

fn default_orchestration_sub_model() -> String {
    "gemini-4-helium-xhigh".to_string()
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
        "bypasspermissions" | "bypass" | "bypass-permissions" | "turbo" => {
            "bypassPermissions".to_string()
        }
        _ => "default".to_string(),
    }
}

pub fn normalize_antigravity_permission_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "accept-edits" | "acceptedits" | "accept_edits" => "accept-edits".to_string(),
        "auto" => "auto".to_string(),
        "plan" => "plan".to_string(),
        "bypass" | "turbo" | "dontask" | "dont_ask" | "dangerously-skip-permissions" => {
            "bypass".to_string()
        }
        _ => "default".to_string(),
    }
}

pub fn normalize_acp_permission_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bypass" | "turbo" | "auto-approve" | "auto_approve" | "bypasspermissions" => {
            "bypass".to_string()
        }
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
    #[serde(default = "default_acp_permission_mode")]
    pub acp_permission_mode: String,
    #[serde(default)]
    pub claude_minimal_mode: bool,
    #[serde(default)]
    pub linear_api_key: String,
    #[serde(default)]
    pub slack_bot_token: String,
    #[serde(default = "default_orchestration_main_agent")]
    pub orchestration_main_agent: String,
    #[serde(default = "default_orchestration_main_model")]
    pub orchestration_main_model: String,
    #[serde(default = "default_orchestration_sub_agent")]
    pub orchestration_sub_agent: String,
    #[serde(default = "default_orchestration_sub_model")]
    pub orchestration_sub_model: String,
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
            acp_permission_mode: default_acp_permission_mode(),
            claude_minimal_mode: false,
            linear_api_key: String::new(),
            slack_bot_token: String::new(),
            orchestration_main_agent: default_orchestration_main_agent(),
            orchestration_main_model: default_orchestration_main_model(),
            orchestration_sub_agent: default_orchestration_sub_agent(),
            orchestration_sub_model: default_orchestration_sub_model(),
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
    pub acp_permission_mode: Option<String>,
    pub claude_minimal_mode: Option<bool>,
    pub linear_api_key: Option<String>,
    pub slack_bot_token: Option<String>,
    pub orchestration_main_agent: Option<String>,
    pub orchestration_main_model: Option<String>,
    pub orchestration_sub_agent: Option<String>,
    pub orchestration_sub_model: Option<String>,
}

// ============================================================================
// Chats, Messages & Attachments
// ============================================================================

fn default_context_usage_source() -> String {
    "acp".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextWindowUsage {
    pub used: u64,
    pub size: u64,
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cached_read_tokens: Option<u64>,
    #[serde(default)]
    pub cached_write_tokens: Option<u64>,
    #[serde(default)]
    pub thought_tokens: Option<u64>,
    #[serde(default = "default_context_usage_source")]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopicDivergenceSuggestion {
    pub suggested_title: String,
    pub reason: String,
    pub message_id: String,
    pub detected_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkOverlapSuggestion {
    pub work_item_id: String,
    pub work_title: String,
    #[serde(default)]
    pub existing_chat_id: Option<String>,
    #[serde(default)]
    pub existing_swarm_id: Option<String>,
    #[serde(default)]
    pub linear_keys: Vec<String>,
    pub reason: String,
    pub kind: String,
    pub detected_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoutingSuggestion {
    /// `"clank"`, `"orchestration"`, or `"model"`
    pub kind: String,
    /// Short user-facing label, e.g. `"Clank it"`, `"Orchestration"`, `"Claude Opus"`
    pub label: String,
    #[serde(default)]
    pub target_agent_id: Option<String>,
    #[serde(default)]
    pub target_model: Option<String>,
    pub reason: String,
    pub message_id: String,
    pub detected_at: String,
}

impl RoutingSuggestion {
    /// Stable dedupe/dismissal key so dismissing a suggestion suppresses re-raising the
    /// same recommendation on the same chat.
    pub fn dedupe_key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.kind.trim().to_ascii_lowercase(),
            self.target_agent_id
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase(),
            self.target_model
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        )
    }
}

pub const MAX_INBOX_BADGE_CHARS: usize = 40;
pub const MAX_INBOX_SUMMARY_CHARS: usize = 500;
pub const MAX_INBOX_DRAFT_PROMPT_CHARS: usize = 8000;
pub const MAX_INBOX_CONTEXT_ITEMS: usize = 12;
pub const MAX_UI_COMMAND_MESSAGE_CHARS: usize = 500;

pub fn normalize_optional_text(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn normalize_capped_text(raw: Option<&str>, max_chars: usize) -> Option<String> {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let capped: String = trimmed.chars().take(max_chars).collect();
    let final_trimmed = capped.trim();
    if final_trimmed.is_empty() {
        None
    } else {
        Some(final_trimmed.to_string())
    }
}

pub fn normalize_inbox_badge(raw: Option<&str>) -> Option<String> {
    normalize_capped_text(raw, MAX_INBOX_BADGE_CHARS)
}

pub fn normalize_inbox_summary(raw: Option<&str>) -> Option<String> {
    normalize_capped_text(raw, MAX_INBOX_SUMMARY_CHARS)
}

pub fn normalize_inbox_draft_prompt(raw: Option<&str>) -> Option<String> {
    normalize_capped_text(raw, MAX_INBOX_DRAFT_PROMPT_CHARS)
}

pub fn normalize_inbox_context_items(items: Vec<AttachedContextItem>) -> Vec<AttachedContextItem> {
    items.into_iter().take(MAX_INBOX_CONTEXT_ITEMS).collect()
}

pub fn normalize_and_validate_inbox_state(raw: Option<&str>) -> Result<Option<String>, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some("pending") => Ok(Some("pending".to_string())),
        Some("accepted") => Ok(Some("accepted".to_string())),
        Some("dismissed") => Ok(Some("dismissed".to_string())),
        Some(other) => Err(format!(
            "Invalid inbox_state '{other}': must be one of 'pending', 'accepted', or 'dismissed'"
        )),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub title_locked: bool,
    #[serde(default)]
    pub topic_divergence: Option<TopicDivergenceSuggestion>,
    #[serde(default)]
    pub work_overlap: Option<WorkOverlapSuggestion>,
    #[serde(default)]
    pub routing_suggestion: Option<RoutingSuggestion>,
    pub model: String,
    #[serde(default = "default_agent_id")]
    pub agent_id: String,
    pub project_id: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub handoff_from_chat_id: Option<String>,
    #[serde(default)]
    pub parent_chat_id: Option<String>,
    #[serde(default)]
    pub quoted_text: Option<String>,
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub context_usage: Option<ContextWindowUsage>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub inbox_state: Option<String>,
    #[serde(default)]
    pub inbox_badge: Option<String>,
    #[serde(default)]
    pub inbox_summary: Option<String>,
    #[serde(default)]
    pub inbox_draft_prompt: Option<String>,
    #[serde(default)]
    pub inbox_context_items: Vec<AttachedContextItem>,
    pub last_message_preview: String,
    pub last_message_at: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CreateChatReq {
    pub title: Option<String>,
    pub model: Option<String>,
    pub agent_id: Option<String>,
    pub project_id: Option<String>,
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    #[serde(default)]
    pub use_worktree: bool,
    pub worktree_hint: Option<String>,
    pub handoff_from_chat_id: Option<String>,
    pub parent_chat_id: Option<String>,
    pub quoted_text: Option<String>,
    #[serde(skip_deserializing)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub inbox_state: Option<String>,
    #[serde(default)]
    pub inbox_badge: Option<String>,
    #[serde(default)]
    pub inbox_summary: Option<String>,
    #[serde(default)]
    pub inbox_draft_prompt: Option<String>,
    #[serde(default)]
    pub inbox_context_items: Vec<AttachedContextItem>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateChatReq {
    pub title: Option<String>,
    #[serde(default)]
    pub title_locked: Option<bool>,
    #[serde(default)]
    pub dismiss_topic_divergence: bool,
    #[serde(default)]
    pub dismiss_work_overlap: bool,
    #[serde(default)]
    pub dismiss_routing_suggestion: bool,
    pub model: Option<String>,
    pub agent_id: Option<String>,
    /// Pass `Some("")` to clear `project_id` to `None`.
    pub project_id: Option<String>,
    /// Pass `Some("")` to clear `branch` to `None`.
    pub branch: Option<String>,
    /// Pass `Some("")` to clear `worktree_path` to `None`.
    pub worktree_path: Option<String>,
    /// When true, create a new git worktree for this chat (using `branch` or the chat's current branch as base).
    #[serde(default)]
    pub use_worktree: bool,
    /// When true on a worktree chat, explicitly leave the worktree and switch branches in the primary repo.
    #[serde(default)]
    pub leave_worktree: bool,
    /// Optional slug hint for the generated worktree directory & branch name.
    #[serde(default)]
    pub worktree_hint: Option<String>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    /// Omit to leave unchanged; pass `null` or `""` to clear to `None`.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub inbox_state: Option<Option<String>>,
    /// Omit to leave unchanged; pass `null` or `""` to clear to `None`.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub inbox_badge: Option<Option<String>>,
    /// Omit to leave unchanged; pass `null` or `""` to clear to `None`.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub inbox_summary: Option<Option<String>>,
    /// Omit to leave unchanged; pass `null` or `""` to clear to `None`.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub inbox_draft_prompt: Option<Option<String>>,
    /// Omit to leave unchanged; pass `[]` to clear.
    #[serde(default)]
    pub inbox_context_items: Option<Vec<AttachedContextItem>>,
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

fn default_plan_status() -> String {
    "pending".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlanEntry {
    pub content: String,
    #[serde(default = "default_plan_status")]
    pub status: String, // "pending" | "in_progress" | "completed" | "skipped" | "failed"
    #[serde(default)]
    pub priority: Option<String>, // "high" | "medium" | "low"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub input: Option<serde_json::Value>,
    #[serde(default)]
    pub output: Option<serde_json::Value>,
    #[serde(default)]
    pub diff: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachedContextItem {
    pub id: String,
    pub kind: String, // "linear" | "slack" | "diff" | "quote" | "side_chat" | "doc_comments" | "custom"
    pub ref_id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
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
    #[serde(default)]
    pub thoughts: Vec<String>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallRecord>,
    #[serde(default)]
    pub plan: Vec<PlanEntry>,
    #[serde(default)]
    pub context_items: Vec<AttachedContextItem>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SendChatMessageReq {
    #[serde(default)]
    pub content: String,
    pub model: Option<String>,
    pub agent_id: Option<String>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub context_items: Vec<AttachedContextItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PatchMessageReq {
    pub content: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct RegenerateReq {
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveStreamSnapshot {
    pub chat_id: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub thoughts: Vec<String>,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallRecord>,
    #[serde(default)]
    pub plan: Vec<PlanEntry>,
    #[serde(default)]
    pub context_usage: Option<ContextWindowUsage>,
    pub started_at_ms: i64,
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
    #[serde(default)]
    pub default_branch: Option<String>,
    #[serde(default)]
    pub default_use_worktree: bool,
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
    /// Pass `Some("")` to clear `default_branch` to `None`.
    pub default_branch: Option<String>,
    pub default_use_worktree: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectGitBranch {
    pub name: String,
    pub is_current: bool,
    pub is_worktree: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectGitBranchesResponse {
    pub is_git_repo: bool,
    pub repo_root: Option<String>,
    pub current_branch: Option<String>,
    pub branches: Vec<ProjectGitBranch>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatGitStatusKind {
    Merged,
    PrOpen,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatGitStatus {
    pub kind: ChatGitStatusKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_url: Option<String>,
    #[serde(default)]
    pub pr_draft: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderPermissionModeOption {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderModelsGroup {
    pub provider: String,
    pub available: bool,
    pub source: String,
    pub current_model_id: Option<String>,
    pub models: Vec<ProviderModelOption>,
    #[serde(default)]
    pub permission_modes: Vec<ProviderPermissionModeOption>,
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
// ACP Agent Registry, Permissions, Git Diff, Handoff, Approvals & Screenshots
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_acp_transport")]
    pub transport: String, // "acp" | "claude_cli"
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub default_model: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub builtin: bool,
}

fn default_acp_transport() -> String {
    "acp".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatusView {
    #[serde(flatten)]
    pub config: AgentConfig,
    pub available: bool,
    pub resolved_command: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertAgentReq {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_acp_transport")]
    pub transport: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub default_model: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String, // "allow_once" | "allow_always" | "reject_once" | "reject_always"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRequestEvent {
    pub id: String,
    pub chat_id: String,
    pub agent_id: String,
    pub tool_call_id: String,
    pub title: String,
    pub kind: String,
    pub options: Vec<PermissionOption>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionDecisionReq {
    pub outcome: String, // "selected" | "cancelled"
    pub option_id: Option<String>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDiffFile {
    pub path: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
    #[serde(default, skip_serializing_if = "is_false")]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDiffResponse {
    pub available: bool,
    pub repo_root: Option<String>,
    pub branch: Option<String>,
    pub files: Vec<GitDiffFile>,
    pub raw_diff: String,
    pub truncated: bool,
    pub summary: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffPreviewResponse {
    pub source_chat_id: String,
    pub summary: String,
    pub git_diff: GitDiffResponse,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HandoffReq {
    pub target_agent_id: String,
    pub target_model: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub instructions: Option<String>,
    #[serde(default = "default_true")]
    pub include_git_diff: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffResponse {
    pub chat: Chat,
    pub initial_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequestRecord {
    pub id: String,
    pub chat_id: Option<String>,
    pub source: String, // "linear" | "slack"
    pub action: String, // "slack.post" | "linear.comment" | "linear.update"
    pub summary: String,
    pub payload: serde_json::Value,
    pub status: String, // "pending" | "approved" | "rejected" | "timed_out"
    pub reason: Option<String>,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalDecisionReq {
    pub decision: String, // "approve" | "reject"
    pub edited_payload: Option<serde_json::Value>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserScreenshot {
    pub id: String,
    pub chat_id: Option<String>,
    pub page_url: String,
    pub title: String,
    pub filename: String,
    pub path: String,
    pub url: String,
    pub created_at: String,
}

// ============================================================================
// Change Guide (Linear-style Review Guide with Risk × Reversibility)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewTier {
    LowPriority,
    Skim,
    MustReview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Low,
    Typical,
    High,
    VeryHigh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReversibilityLevel {
    TwoWay,
    Costly,
    OneWay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    Implementation,
    SchemaMigration,
    ApiContract,
    SecurityAuth,
    InfraConfig,
    Ui,
    Test,
    Documentation,
    Lockfile,
    Generated,
    Formatting,
    Rename,
    Asset,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChangeGuideStats {
    pub reviewable_additions: usize,
    pub reviewable_deletions: usize,
    pub total_additions: usize,
    pub total_deletions: usize,
    pub must_review_files: usize,
    pub skim_files: usize,
    pub low_priority_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeGuideFile {
    pub path: String,
    pub status: String,
    pub tier: ReviewTier,
    pub category: FileCategory,
    pub risk: RiskLevel,
    pub reversibility: ReversibilityLevel,
    pub additions: usize,
    pub deletions: usize,
    pub reason: String,
    #[serde(default)]
    pub signals: Vec<String>,
    pub default_collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeGuideChapter {
    pub id: String,
    pub index: usize,
    pub title: String,
    pub tier: ReviewTier,
    pub risk: RiskLevel,
    pub reversibility: ReversibilityLevel,
    pub narrative: String,
    pub why_review: String,
    pub intent_mismatch: Option<String>,
    pub files: Vec<ChangeGuideFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeGuideLowPriority {
    pub summary: String,
    pub files: Vec<ChangeGuideFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeGuideResponse {
    pub available: bool,
    pub error: Option<String>,
    pub source: String, // "deterministic" | "ai"
    pub scope: String,  // "branch" | "uncommitted"
    pub requested_scope: String, // "auto" | "branch" | "uncommitted"
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub diff_fingerprint: String,
    pub generated_at: String,
    pub title: String,
    pub summary: String,
    pub overall_risk: RiskLevel,
    pub overall_reversibility: ReversibilityLevel,
    pub stats: ChangeGuideStats,
    pub chapters: Vec<ChangeGuideChapter>,
    pub low_priority: ChangeGuideLowPriority,
    #[serde(default)]
    pub reviewed_files: Vec<String>,
    pub raw_diff: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct GenerateChangeGuideReq {
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateChangeGuideReviewedReq {
    pub diff_fingerprint: String,
    #[serde(default)]
    pub reviewed_files: Vec<String>,
}

// ============================================================================
// Markdown Files & Inline Document Comments
// ============================================================================

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMarkdownFile {
    pub path: String,
    pub resolved_path: String,
    pub display_path: String,
    pub name: String,
    pub source: String, // "generated" | "modified" | "referenced"
    pub exists: bool,
    pub modified_at: Option<String>,
    pub byte_size: Option<u64>,
    pub open_comment_count: usize,
    pub total_comment_count: usize,
    pub message_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMarkdownFilesResponse {
    pub chat_id: String,
    pub workspace_root: String,
    pub files: Vec<ChatMarkdownFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkdownFileContent {
    pub path: String,
    pub resolved_path: String,
    pub display_path: String,
    pub name: String,
    pub content: String,
    pub modified_at: Option<String>,
    pub byte_size: u64,
    pub line_count: usize,
    pub content_hash: String,
    pub is_markdown: bool,
    pub outside_workspace: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileViewerContent {
    pub path: String,
    pub resolved_path: String,
    pub display_path: String,
    pub name: String,
    pub extension: Option<String>,
    pub mime: String,
    pub viewer_kind: String, // "markdown" | "code" | "text" | "json" | "csv" | "image" | "svg" | "html" | "pdf" | "video" | "audio" | "font" | "binary"
    pub content: Option<String>,
    pub raw_url: String,
    pub modified_at: Option<String>,
    pub byte_size: u64,
    pub line_count: usize,
    pub content_hash: Option<String>,
    pub is_markdown: bool,
    pub supports_comments: bool,
    pub truncated: bool,
    pub outside_workspace: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocComment {
    pub id: String,
    pub chat_id: String,
    pub file_path: String,
    pub quote: String,
    pub heading: Option<String>,
    pub block_index: Option<i64>,
    pub line_start: Option<i64>,
    pub line_end: Option<i64>,
    pub body: String,
    pub status: String, // "open" | "sent" | "resolved"
    pub sent_message_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateDocCommentReq {
    pub file_path: String,
    #[serde(default)]
    pub quote: String,
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub block_index: Option<i64>,
    #[serde(default)]
    pub line_start: Option<i64>,
    #[serde(default)]
    pub line_end: Option<i64>,
    pub body: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateDocCommentReq {
    pub body: Option<String>,
    pub status: Option<String>,
    pub quote: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub heading: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub block_index: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub line_start: Option<Option<i64>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub line_end: Option<Option<i64>>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct MarkDocCommentsSentReq {
    #[serde(default)]
    pub comment_ids: Vec<String>,
    #[serde(default)]
    pub sent_message_id: Option<String>,
}

// ============================================================================
// UI State & Command Bridge
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiStateSnapshot {
    #[serde(default)]
    pub workspace_view: Option<String>,
    #[serde(default)]
    pub sidebar_tab: Option<String>,
    #[serde(default)]
    pub active_chat_id: Option<String>,
    #[serde(default)]
    pub split_chat_id: Option<String>,
    #[serde(default)]
    pub active_drawer: Option<String>,
    #[serde(default)]
    pub active_clank_id: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiCommandReq {
    pub action: String, // "open" | "toast"
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub drawer: Option<String>,
    #[serde(default)]
    pub split_chat_id: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub tone: Option<String>,
}

pub fn normalize_and_validate_ui_command(mut req: UiCommandReq) -> Result<UiCommandReq, String> {
    req.action = req.action.trim().to_string();
    match req.action.as_str() {
        "open" | "toast" => {}
        "" => return Err("action must not be empty".to_string()),
        other => {
            return Err(format!(
                "Invalid action '{other}': must be one of 'open' or 'toast'"
            ));
        }
    }

    req.target = normalize_optional_text(req.target.as_deref());
    req.id = normalize_optional_text(req.id.as_deref());
    req.drawer = normalize_optional_text(req.drawer.as_deref());
    req.split_chat_id = normalize_optional_text(req.split_chat_id.as_deref());
    req.message = normalize_optional_text(req.message.as_deref());
    req.tone = normalize_optional_text(req.tone.as_deref());

    if let Some(ref target) = req.target {
        if !matches!(target.as_str(), "chat" | "team" | "clank") {
            return Err(format!(
                "Invalid target '{target}': must be one of 'chat', 'team', or 'clank'"
            ));
        }
    } else if req.action == "open" {
        return Err("target is required for action 'open' (one of 'chat', 'team', 'clank')".to_string());
    }

    if let Some(ref drawer) = req.drawer {
        if !matches!(
            drawer.as_str(),
            "diff" | "files" | "docs" | "linear" | "clank" | "none"
        ) {
            return Err(format!(
                "Invalid drawer '{drawer}': must be one of 'diff', 'files', 'docs', 'linear', 'clank', or 'none'"
            ));
        }
    }

    if let Some(ref tone) = req.tone {
        if !matches!(tone.as_str(), "info" | "success" | "warning" | "error") {
            return Err(format!(
                "Invalid tone '{tone}': must be one of 'info', 'success', 'warning', or 'error'"
            ));
        }
    }

    if let Some(ref msg) = req.message {
        if msg.chars().count() > MAX_UI_COMMAND_MESSAGE_CHARS {
            return Err(format!(
                "message exceeds maximum length of {MAX_UI_COMMAND_MESSAGE_CHARS} characters"
            ));
        }
    } else if req.action == "toast" {
        return Err("message is required for action 'toast'".to_string());
    }

    Ok(req)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaudeDesktopHandoff {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub ticket_code: Option<String>,
    pub ticket_url: Option<String>,
    pub project_id: Option<String>,
    pub source_chat_id: Option<String>,
    pub claude_chat_url: Option<String>,
    pub artifact_url: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct CreateClaudeDesktopHandoffReq {
    pub title: String,
    pub prompt: String,
    pub ticket_code: Option<String>,
    pub ticket_url: Option<String>,
    pub project_id: Option<String>,
    pub source_chat_id: Option<String>,
    pub claude_chat_url: Option<String>,
    pub artifact_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct UpdateClaudeDesktopHandoffReq {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub claude_chat_url: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub artifact_url: Option<Option<String>>,
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectArtifactHintResponse {
    pub uses_claude_artifacts: bool,
    pub source: Option<String>,
}
