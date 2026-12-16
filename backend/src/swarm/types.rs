use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Supported agent CLI providers for swarm workers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    /// Local `claude` CLI using the user's Claude subscription + Claude Design / Artifact tools.
    Claude,
    /// Local `agy` CLI (Gemini 4 Neon/Hydrogen/Carbon/Orchestrator + Antigravity Claude overflow).
    Agy,
    /// Local `agent` (Cursor) CLI (Grok / multi-model).
    Cursor,
    /// Deterministic in-process mock worker for offline tests & UI prototyping.
    Mock,
}

impl BackendKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackendKind::Claude => "claude",
            BackendKind::Agy => "agy",
            BackendKind::Cursor => "cursor",
            BackendKind::Mock => "mock",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-sub" | "claude-code" => Some(BackendKind::Claude),
            "agy" | "antigravity" | "gemini" => Some(BackendKind::Agy),
            "cursor" | "agent" => Some(BackendKind::Cursor),
            "mock" => Some(BackendKind::Mock),
            _ => None,
        }
    }

    pub fn infer_from_model(model: &str) -> Self {
        let m = model.to_ascii_lowercase();
        if m.starts_with("mock") {
            BackendKind::Mock
        } else if m.starts_with("gemini") || m.starts_with("agy:") {
            BackendKind::Agy
        } else if m.starts_with("cursor:") || m.starts_with("grok") {
            BackendKind::Cursor
        } else if m.starts_with("claude")
            || m.contains("opus")
            || m.contains("sonnet")
            || m.contains("haiku")
        {
            BackendKind::Claude
        } else {
            BackendKind::Agy
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelFamily {
    Claude,
    Gemini,
    Grok,
    Other,
}

impl ModelFamily {
    pub fn from_model(model: &str, backend: BackendKind) -> Self {
        let m = model.to_ascii_lowercase();
        if m.contains("claude") || m.contains("opus") || m.contains("sonnet") || m.contains("haiku")
        {
            ModelFamily::Claude
        } else if m.contains("gemini") {
            ModelFamily::Gemini
        } else if m.contains("grok") {
            ModelFamily::Grok
        } else {
            match backend {
                BackendKind::Claude => ModelFamily::Claude,
                BackendKind::Agy => ModelFamily::Gemini,
                BackendKind::Cursor => ModelFamily::Grok,
                BackendKind::Mock => ModelFamily::Other,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceMode {
    Inherit,
    Share,
    Branch,
}

impl Default for WorkspaceMode {
    fn default() -> Self {
        Self::Inherit
    }
}

impl WorkspaceMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            WorkspaceMode::Inherit => "inherit",
            WorkspaceMode::Share => "share",
            WorkspaceMode::Branch => "branch",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "inherit" => Some(WorkspaceMode::Inherit),
            "share" => Some(WorkspaceMode::Share),
            "branch" => Some(WorkspaceMode::Branch),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberState {
    Waiting,
    Working,
    Stopped,
    Killed,
}

impl MemberState {
    pub fn as_str(&self) -> &'static str {
        match self {
            MemberState::Waiting => "waiting",
            MemberState::Working => "working",
            MemberState::Stopped => "stopped",
            MemberState::Killed => "killed",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "waiting" => Some(MemberState::Waiting),
            "working" => Some(MemberState::Working),
            "stopped" => Some(MemberState::Stopped),
            "killed" => Some(MemberState::Killed),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub thinking_tokens: u64,
    pub cost_usd: f64,
    pub turns: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemberActivity {
    pub kind: String,
    pub detail: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub role: String,
    pub group_name: Option<String>,
    pub added_by: String,
    pub backend: BackendKind,
    pub model: String,
    pub effort: Option<String>,
    pub family: ModelFamily,
    pub workspace_mode: WorkspaceMode,
    pub workspace_path: String,
    pub git_branch: Option<String>,
    pub state: MemberState,
    pub session_id: Option<String>,
    pub channels: Vec<String>,
    pub default_channel: String,
    pub mentions_only: bool,
    pub last_read_seq: i64,
    pub last_post_seq: Option<i64>,
    pub last_post_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub quota_exhausted: bool,
    pub activity: Option<MemberActivity>,
    pub usage: TokenUsage,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub name: String,
    pub topic: String,
    pub created_by: String,
    pub archived: bool,
    pub subscribers: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotRef {
    pub seq: i64,
    pub author: String,
    pub path: String,
    pub caption: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardMessage {
    pub seq: i64,
    pub channel: String,
    pub author: String,
    pub text: String,
    pub mentions: Vec<String>,
    pub channel_mentions: Vec<String>,
    pub seq_refs: Vec<i64>,
    pub is_done: bool,
    pub is_stall: bool,
    pub screenshots: Vec<ScreenshotRef>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlanGoal {
    pub title: String,
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanThread {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub tasks: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SwarmPlan {
    pub goal: PlanGoal,
    pub tasks: BTreeMap<String, String>,
    pub threads: Vec<PlanThread>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveStatus {
    pub text: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmMeta {
    pub id: String,
    pub title: String,
    pub repo_root: String,
    pub chat_id: Option<String>,
    pub status: String, // "live" | "done" | "stopped"
    #[serde(default)]
    pub live_status: Option<LiveStatus>,
    pub head_seq: i64,
    pub active_members: usize,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadProgress {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub status: String, // "done" | "in_progress" | "pending"
    pub done_count: usize,
    pub total_count: usize,
    pub tasks: Vec<TaskProgress>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskProgress {
    pub member: String,
    pub description: String,
    pub done: bool,
    pub state: Option<MemberState>,
    pub last_done_seq: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamCard {
    pub name: String,
    pub role: String,
    pub backend: BackendKind,
    pub model: String,
    pub family: ModelFamily,
    pub state: MemberState,
    pub summary: String,
    pub activity: Option<MemberActivity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmOverview {
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub live_status: Option<LiveStatus>,
    pub goal: PlanGoal,
    pub tasks_done: usize,
    pub tasks_total: usize,
    pub threads: Vec<ThreadProgress>,
    pub team: Vec<TeamCard>,
    pub screenshots: Vec<ScreenshotRef>,
    pub board_count: i64,
    pub active_member_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    pub role: String,
    pub backend: BackendKind,
    pub model: String,
    pub family: ModelFamily,
    pub state: MemberState,
    pub added_by: String,
    pub group_name: Option<String>,
    pub post_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub kind: String, // "spawn" | "mention"
    pub count: usize,
    pub last_seq: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    pub backend: BackendKind,
    pub family: ModelFamily,
    pub effort: Option<String>,
    pub pool: String,
    pub quota_remaining: Option<String>,
    pub quota_resets: Option<String>,
    pub available: bool,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaPoolStatus {
    pub pool: String,
    pub backend: BackendKind,
    pub five_hour_remaining: Option<String>,
    pub five_hour_resets: Option<String>,
    pub weekly_remaining: Option<String>,
    pub weekly_resets: Option<String>,
    pub exhausted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelsResponse {
    pub models: Vec<ModelInfo>,
    pub pools: Vec<QuotaPoolStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmSnapshot {
    pub meta: SwarmMeta,
    pub overview: SwarmOverview,
    pub plan: SwarmPlan,
    pub members: Vec<Member>,
    pub channels: Vec<Channel>,
    pub board: Vec<BoardMessage>,
    pub graph: SwarmGraph,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SwarmEvent {
    TitleUpdated {
        title: String,
    },
    PlanUpdated {
        plan: SwarmPlan,
        overview: SwarmOverview,
    },
    BoardPost {
        message: BoardMessage,
    },
    MemberAdded {
        member: Member,
    },
    MemberState {
        name: String,
        state: MemberState,
        last_error: Option<String>,
        quota_exhausted: bool,
    },
    MemberActivity {
        name: String,
        activity: MemberActivity,
    },
    MemberModelChanged {
        name: String,
        backend: BackendKind,
        model: String,
        effort: Option<String>,
        reason: Option<String>,
    },
    MemberUsage {
        name: String,
        usage: TokenUsage,
    },
    ChannelCreated {
        channel: Channel,
    },
    ChannelUpdated {
        channel: Channel,
    },
    StallAlert {
        seq: i64,
        target: String,
        reason: String,
    },
    QuotaWarning {
        member: String,
        pool: String,
        detail: String,
    },
    SwarmStatus {
        status: String,
    },
    LiveStatusUpdated {
        live_status: Option<LiveStatus>,
    },
}

// --- API Request/Response payloads ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSwarmRequest {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default = "default_title")]
    pub title: String,
    #[serde(default)]
    pub repo_root: Option<String>,
    #[serde(default)]
    pub chat_id: Option<String>,
    #[serde(default = "default_stall_secs")]
    pub stall_secs: u64,
}

fn default_title() -> String {
    "Multi-model swarm".to_string()
}

fn default_stall_secs() -> u64 {
    180
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddWorkerRequest {
    pub name: String,
    pub brief: String,
    #[serde(default)]
    pub backend: Option<BackendKind>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub workspace: WorkspaceMode,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub n: Option<usize>,
    #[serde(default)]
    pub tasks: Option<Vec<String>>,
    #[serde(default)]
    pub fork: Option<String>,
    #[serde(default)]
    pub added_by: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddWorkerResponse {
    pub members: Vec<Member>,
    pub posts: Vec<BoardMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostMessageRequest {
    #[serde(default = "default_coordinator")]
    pub author: String,
    pub text: String,
    #[serde(default)]
    pub channel: Option<String>,
}

fn default_coordinator() -> String {
    "coordinator".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchModelRequest {
    pub model: String,
    #[serde(default)]
    pub backend: Option<BackendKind>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub caller: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KillMemberRequest {
    #[serde(default)]
    pub caller: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTitleRequest {
    pub title: String,
    #[serde(default)]
    pub caller: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetLiveStatusRequest {
    pub text: String,
    #[serde(default)]
    pub caller: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateChannelRequest {
    pub name: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub caller: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelSubRequest {
    pub member: String,
    #[serde(default)]
    pub caller: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaitResponse {
    pub woken: bool,
    pub head_seq: i64,
    pub messages: Vec<BoardMessage>,
}
