export interface Attachment {
  id: string;
  filename: string;
  original_name: string;
  mime: string;
  size: number;
  url: string;
  is_image: boolean;
  created_at: string;
}

export interface PlanEntry {
  content: string;
  status: string;
  priority?: string | null;
}

export interface ToolCallRecord {
  id: string;
  title: string;
  kind: string;
  status: string;
  input?: unknown;
  output?: unknown;
  diff?: string | null;
}

export type ContextItemKind =
  | 'linear'
  | 'slack'
  | 'diff'
  | 'quote'
  | 'side_chat'
  | 'doc_comments'
  | 'custom';

export interface AttachedContextItem {
  id: string;
  kind: ContextItemKind;
  ref_id: string;
  title: string;
  subtitle: string;
  url?: string | null;
  snippet: string;
  metadata?: unknown;
}

export interface ContextWindowUsage {
  used: number;
  size: number;
  input_tokens?: number | null;
  output_tokens?: number | null;
  cached_read_tokens?: number | null;
  cached_write_tokens?: number | null;
  thought_tokens?: number | null;
  source: 'acp' | 'claude_cli' | 'estimated' | string;
}

export interface TopicDivergenceSuggestion {
  suggested_title: string;
  reason: string;
  message_id: string;
  detected_at: string;
}

export interface WorkOverlapSuggestion {
  work_item_id: string;
  work_title: string;
  existing_chat_id?: string | null;
  existing_swarm_id?: string | null;
  linear_keys?: string[];
  reason: string;
  kind: 'linear_key' | 'branch' | 'area' | 'topic' | string;
  detected_at: string;
}

export interface RoutingSuggestion {
  kind: 'clank' | 'orchestration' | 'model' | string;
  label: string;
  target_agent_id?: string | null;
  target_model?: string | null;
  reason: string;
  message_id: string;
  detected_at: string;
}

export type WorkStatus = 'in_flight' | 'blocked' | 'review' | 'done';

export interface WorkItem {
  id: string;
  title: string;
  summary: string;
  status: WorkStatus;
  project_id: string | null;
  branch: string | null;
  chat_id: string | null;
  swarm_id: string | null;
  linear_keys: string[];
  areas: string[];
  owner: string;
  notes_count: number;
  created_at: string;
  updated_at: string;
}

export interface WorkNote {
  id: string;
  work_item_id: string;
  author: string;
  text: string;
  created_at: string;
}

export interface WorkActivityEntry {
  id: string;
  work_item_id: string;
  work_title: string;
  chat_id: string | null;
  swarm_id: string | null;
  author: string;
  text: string;
  created_at: string;
}

export interface WorkBoardSnapshot {
  items: WorkItem[];
  recent_notes: WorkActivityEntry[];
}

export interface WorkItemDetail {
  item: WorkItem;
  notes: WorkNote[];
}

export interface UpsertWorkItemInput {
  id?: string;
  title: string;
  summary?: string;
  status?: WorkStatus;
  project_id?: string | null;
  branch?: string | null;
  chat_id?: string | null;
  swarm_id?: string | null;
  linear_keys?: string[];
  areas?: string[];
  owner?: string;
}

export interface UpdateWorkItemInput {
  title?: string;
  summary?: string;
  status?: WorkStatus;
  project_id?: string;
  branch?: string;
  linear_keys?: string[];
  areas?: string[];
  owner?: string;
}

export interface Chat {
  id: string;
  title: string;
  title_locked?: boolean;
  topic_divergence?: TopicDivergenceSuggestion | null;
  work_overlap?: WorkOverlapSuggestion | null;
  routing_suggestion?: RoutingSuggestion | null;
  model: string;
  agent_id: string;
  project_id: string | null;
  branch: string | null;
  worktree_path: string | null;
  handoff_from_chat_id: string | null;
  parent_chat_id?: string | null;
  quoted_text?: string | null;
  pinned: boolean;
  archived?: boolean;
  context_usage?: ContextWindowUsage | null;
  /** Session chat_id of the agent/persona that created this chat (e.g. "team:pm"); null for the user. */
  created_by?: string | null;
  /** Bot Inbox lifecycle for chats a bot prepared for the user; null/absent for normal chats. */
  inbox_state?: InboxState | null;
  /** Short status pill such as "Prepping" or "Spec ready". */
  inbox_badge?: string | null;
  inbox_summary?: string | null;
  /** Optional pre-filled starting prompt for lightweight bot-staged drafts. */
  inbox_draft_prompt?: string | null;
  /** Optional attached context items (e.g. Linear ticket) staged with an Inbox draft. */
  inbox_context_items?: AttachedContextItem[];
  last_message_preview: string;
  last_message_at: string;
  created_at: string;
  updated_at: string;
}

export type InboxState = 'pending' | 'accepted' | 'dismissed';

export interface CreateChatInput {
  title?: string;
  model?: string;
  agent_id?: string;
  project_id?: string | null;
  branch?: string | null;
  worktree_path?: string | null;
  use_worktree?: boolean;
  worktree_hint?: string | null;
  handoff_from_chat_id?: string | null;
  parent_chat_id?: string | null;
  quoted_text?: string | null;
  inbox_state?: InboxState | null;
  inbox_badge?: string | null;
  inbox_summary?: string | null;
  inbox_draft_prompt?: string | null;
  inbox_context_items?: AttachedContextItem[];
}

/** Omitted fields are left unchanged; `null` clears the inbox fields. */
export interface UpdateChatInput {
  title?: string;
  title_locked?: boolean;
  dismiss_topic_divergence?: boolean;
  dismiss_work_overlap?: boolean;
  dismiss_routing_suggestion?: boolean;
  model?: string;
  agent_id?: string;
  project_id?: string;
  branch?: string | null;
  worktree_path?: string | null;
  use_worktree?: boolean;
  worktree_hint?: string | null;
  pinned?: boolean;
  archived?: boolean;
  inbox_state?: InboxState | null;
  inbox_badge?: string | null;
  inbox_summary?: string | null;
  inbox_draft_prompt?: string | null;
  inbox_context_items?: AttachedContextItem[];
}

/** Mirrors the backend `UiStateSnapshot` reported via `POST /api/ui/state`. */
export interface UiStateSnapshot {
  workspace_view?: string | null;
  sidebar_tab?: string | null;
  active_chat_id?: string | null;
  split_chat_id?: string | null;
  active_drawer?: string | null;
  active_clank_id?: string | null;
  updated_at?: string | null;
}

/** Mirrors the backend `UiCommandReq` broadcast as a `ui_command` WS event. */
export interface UiCommand {
  action: string;
  target?: string | null;
  id?: string | null;
  drawer?: string | null;
  split_chat_id?: string | null;
  message?: string | null;
  tone?: string | null;
}

export interface ChatMessage {
  id: string;
  chat_id: string;
  role: 'user' | 'assistant';
  content: string;
  model: string | null;
  attachments: Attachment[];
  thoughts: string[];
  tool_calls: ToolCallRecord[];
  plan?: PlanEntry[];
  context_items: AttachedContextItem[];
  created_at: string;
  /** True for client-side optimistic messages before backend confirmation. */
  pending?: boolean;
}

export interface Project {
  id: string;
  name: string;
  description: string;
  path: string;
  color: string;
  default_branch: string | null;
  default_use_worktree: boolean;
  created_at: string;
  updated_at: string;
}

export interface ProjectGitBranch {
  name: string;
  is_current: boolean;
  is_worktree: boolean;
}

export interface ProjectGitBranchesResponse {
  is_git_repo: boolean;
  repo_root: string | null;
  current_branch: string | null;
  branches: ProjectGitBranch[];
  error: string | null;
}

export type ChatGitStatusKind = 'merged' | 'pr_open';

export interface ChatGitStatus {
  kind: ChatGitStatusKind;
  branch?: string | null;
  pr_number?: number | null;
  pr_title?: string | null;
  pr_url?: string | null;
  pr_draft?: boolean;
  detail?: string | null;
}

export interface AppSettings {
  user_name: string;
  theme: string;
  accent: string;
  send_with_cmd_enter: boolean;
  execution_mode: string;
  antigravity_cli_path: string;
  antigravity_model: string;
  antigravity_agent: string;
  antigravity_minimal_customizations: boolean;
  antigravity_working_dir: string;
  antigravity_permission_mode: string;
  claude_cli_path: string;
  claude_model: string;
  claude_permission_mode: string;
  acp_permission_mode: string;
  claude_minimal_mode: boolean;
  linear_api_key: string;
  slack_bot_token: string;
  orchestration_main_agent: string;
  orchestration_main_model: string;
  orchestration_sub_agent: string;
  orchestration_sub_model: string;
}

export interface SearchChatHit {
  id: string;
  title: string;
  project_id: string | null;
  last_message_preview: string;
  updated_at: string;
}

export interface SearchMessageHit {
  id: string;
  chat_id: string;
  chat_title: string;
  role: string;
  snippet: string;
  created_at: string;
}

export interface SearchResults {
  chats: SearchChatHit[];
  messages: SearchMessageHit[];
}

export interface SkillInfo {
  name: string;
  description: string;
  argument_hint?: string | null;
  source: 'acp' | 'project' | 'user' | string;
  path?: string | null;
}

export interface SkillsResponse {
  skills: SkillInfo[];
  workspace_dir: string | null;
}

export interface IntegrationCheck {
  id: string;
  name: string;
  available: boolean;
  active_transport: string;
  version: string | null;
  detail: string;
  binary_path: string | null;
}

export interface IntegrationsStatusResponse {
  antigravity: IntegrationCheck;
  claude_code: IntegrationCheck;
}

export interface ProviderModelOption {
  id: string;
  name: string;
  provider: string;
  is_default?: boolean;
}

export interface ProviderPermissionModeOption {
  id: string;
  name: string;
  description?: string;
}

export interface ProviderModelsGroup {
  provider: string;
  available: boolean;
  source: string;
  current_model_id: string | null;
  models: ProviderModelOption[];
  permission_modes?: ProviderPermissionModeOption[];
  error: string | null;
}

export interface IntegrationsModelsResponse {
  antigravity: ProviderModelsGroup;
  claude_code: ProviderModelsGroup;
  fetched_at: string;
}

export interface AntigravityQuotaBucket {
  id: string;
  name: string;
  window: string;
  remaining_fraction: number;
  remaining_pct: number;
  used_pct: number;
  reset_time: string | null;
  description: string | null;
}

export interface AntigravityQuotaGroup {
  name: string;
  description: string | null;
  buckets: AntigravityQuotaBucket[];
}

export interface AntigravityUsageResponse {
  available: boolean;
  description: string | null;
  groups: AntigravityQuotaGroup[];
  fetched_at: string;
  error: string | null;
}

export interface AgentStatusView {
  id: string;
  name: string;
  description: string;
  transport: string;
  command: string;
  args: string[];
  env: Record<string, string>;
  default_model: string;
  enabled: boolean;
  builtin: boolean;
  available: boolean;
  resolved_command: string | null;
}

export interface UpsertAgentRequest {
  id: string;
  name: string;
  description?: string;
  transport?: string;
  command: string;
  args?: string[];
  env?: Record<string, string>;
  default_model?: string;
  enabled?: boolean;
}

export type McpTransport = 'stdio' | 'http' | 'sse';

export interface McpServerConfig {
  id: string;
  name: string;
  description: string;
  transport: McpTransport;
  command: string;
  args: string[];
  env: Record<string, string>;
  url: string;
  headers: Record<string, string>;
  enabled: boolean;
}

export interface UpsertMcpServerRequest {
  id: string;
  name?: string;
  description?: string;
  transport?: McpTransport;
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  url?: string;
  headers?: Record<string, string>;
  enabled?: boolean;
}

export interface DiscoveredMcpServer {
  source: string;
  source_label: string;
  config: McpServerConfig;
  already_configured: boolean;
}

export type McpSignInStatus = 'needs_sign_in' | 'signing_in' | 'signed_in' | 'expired';

export interface McpSignInServer {
  server: string;
  status: McpSignInStatus;
  url: string;
}

export interface McpSignInSnapshot {
  /** The workspace whose servers were checked; `null` when no check is running. */
  workspace_dir: string | null;
  servers: McpSignInServer[];
}

export interface WorkspaceTrust {
  /** Main checkout of the repo; worktrees and local clones share its decision. */
  root: string;
  /** `null` until the user has been asked. */
  trusted: boolean | null;
  /** MCP servers the workspace declares; empty in the trusted-workspaces list. */
  servers: string[];
}

export interface ImportMcpServersResponse {
  count: number;
  imported: McpServerConfig[];
  servers: McpServerConfig[];
}

export interface AgentComponentUpdate {
  name: string;
  installed_version: string | null;
  latest_version: string | null;
  update_available: boolean;
}

export interface AgentUpdateInfo {
  id: string;
  name: string;
  brand: 'claude' | 'gemini' | string;
  attached: boolean;
  installed_version: string | null;
  latest_version: string | null;
  update_available: boolean;
  components: AgentComponentUpdate[];
  error?: string;
}

export interface AgentUpdatesStatusResponse {
  agents: AgentUpdateInfo[];
  checked_at: string;
  cached: boolean;
}

export interface AgentUpdateOutcome {
  id: string;
  name: string;
  brand: 'claude' | 'gemini' | string;
  success: boolean;
  previous_version: string | null;
  new_version: string | null;
  detail: string;
}

export interface UpdateAgentsResponse {
  outcomes: AgentUpdateOutcome[];
  status: AgentUpdatesStatusResponse;
}

export interface PermissionOption {
  option_id: string;
  name: string;
  kind: string;
}

export interface PermissionRequestEvent {
  id: string;
  chat_id: string;
  agent_id: string;
  tool_call_id: string;
  title: string;
  kind: string;
  options: PermissionOption[];
  created_at: string;
}

export interface PermissionResolvedEvent {
  id: string;
  chat_id: string;
  outcome: string;
  option_id: string | null;
}

export interface ApprovalRequestRecord {
  id: string;
  chat_id: string | null;
  source: 'linear' | 'slack';
  action: string;
  summary: string;
  payload: Record<string, any>;
  status: 'pending' | 'approved' | 'rejected' | 'timed_out';
  reason?: string | null;
  created_at: string;
  resolved_at?: string | null;
}

export interface GitDiffFile {
  path: string;
  status: string;
  additions: number;
  deletions: number;
  truncated?: boolean;
}

export interface GitDiffResponse {
  available: boolean;
  repo_root: string | null;
  branch: string | null;
  files: GitDiffFile[];
  raw_diff: string;
  truncated: boolean;
  summary: string;
  error: string | null;
}

export type ChangeGuideScope = 'auto' | 'branch' | 'uncommitted';
export type ReviewTier = 'must_review' | 'skim' | 'low_priority';
export type RiskLevel = 'low' | 'typical' | 'high' | 'very_high';
export type ReversibilityLevel = 'two_way' | 'costly' | 'one_way';
export type FileCategory =
  | 'implementation'
  | 'schema_migration'
  | 'api_contract'
  | 'security_auth'
  | 'infra_config'
  | 'ui'
  | 'test'
  | 'documentation'
  | 'lockfile'
  | 'generated'
  | 'formatting'
  | 'rename'
  | 'asset';

export interface ChangeGuideStats {
  reviewable_additions: number;
  reviewable_deletions: number;
  total_additions: number;
  total_deletions: number;
  must_review_files: number;
  skim_files: number;
  low_priority_files: number;
}

export interface ChangeGuideFile {
  path: string;
  status: string;
  tier: ReviewTier;
  category: FileCategory;
  risk: RiskLevel;
  reversibility: ReversibilityLevel;
  additions: number;
  deletions: number;
  reason: string;
  signals: string[];
  default_collapsed: boolean;
}

export interface ChangeGuideChapter {
  id: string;
  index: number;
  title: string;
  tier: ReviewTier;
  risk: RiskLevel;
  reversibility: ReversibilityLevel;
  narrative: string;
  why_review: string;
  intent_mismatch: string | null;
  files: ChangeGuideFile[];
}

export interface ChangeGuideLowPriority {
  summary: string;
  files: ChangeGuideFile[];
}

export interface ChangeGuideResponse {
  available: boolean;
  error: string | null;
  source: 'deterministic' | 'ai';
  scope: 'branch' | 'uncommitted';
  requested_scope: ChangeGuideScope;
  branch: string | null;
  base_ref: string | null;
  diff_fingerprint: string;
  generated_at: string;
  title: string;
  summary: string;
  overall_risk: RiskLevel;
  overall_reversibility: ReversibilityLevel;
  stats: ChangeGuideStats;
  chapters: ChangeGuideChapter[];
  low_priority: ChangeGuideLowPriority;
  reviewed_files: string[];
  raw_diff: string;
  truncated: boolean;
}

export interface HandoffPreviewResponse {
  source_chat_id: string;
  summary: string;
  git_diff: GitDiffResponse;
}

export interface HandoffRequest {
  target_agent_id: string;
  target_model?: string;
  title?: string;
  summary?: string;
  instructions?: string;
  include_git_diff?: boolean;
}

export interface HandoffResponse {
  chat: Chat;
  initial_prompt: string;
}

export interface BrowserScreenshot {
  id: string;
  chat_id: string | null;
  page_url: string;
  title: string;
  filename: string;
  path: string;
  url: string;
  created_at: string;
}

export interface ExternalIntegrationsStatus {
  linear: { configured: boolean };
  slack: { configured: boolean };
  browser: {
    playwright_available: boolean;
    installing?: boolean;
    binary_path?: string;
    last_error?: string;
  };
}

export interface LinearComment {
  id: string;
  author?: string;
  user?: string;
  body: string;
  created_at?: string;
  createdAt?: string;
}

export interface LinearIssue {
  id: string;
  identifier?: string;
  title: string;
  description?: string;
  status?: string;
  state?: string | { name?: string };
  priority?: string | number;
  priority_label?: string;
  assignee?: string | { name?: string } | null;
  team?: string;
  labels?: string[];
  url?: string | null;
  updated_at?: string;
  created_at?: string;
  comments?: LinearComment[];
}

export interface LinearIssuesResponse {
  issues: LinearIssue[];
}

export interface LinearIssueDetailResponse {
  issue: LinearIssue;
}

export interface SlackChannel {
  id: string;
  name: string;
  topic?: string;
  purpose?: string;
  is_private?: boolean;
  member_count?: number;
}

export interface SlackChannelsResponse {
  channels: SlackChannel[];
}

export interface SlackMessage {
  ts: string;
  thread_ts?: string | null;
  user?: string;
  username?: string;
  author?: string;
  text: string;
  reply_count?: number;
  created_at?: string;
}

export interface SlackHistoryResponse {
  channel: string;
  messages: SlackMessage[];
}

export interface ActiveStreamSnapshot {
  chat_id: string;
  content: string;
  thoughts: string[];
  tool_calls: ToolCallRecord[];
  plan: PlanEntry[];
  context_usage?: ContextWindowUsage | null;
  started_at_ms: number;
}

export type GrokBotTunnelMode = 'cloudflared' | 'custom';

export interface GrokBotConfig {
  tunnel_mode: GrokBotTunnelMode;
  custom_callback_base_url: string;
  cloudflared_installed: boolean;
  tunnel_running: boolean;
  tunnel_url: string | null;
  tunnel_error: string | null;
  callback_port: number;
}

export interface UpdateGrokBotConfigRequest {
  tunnel_mode?: GrokBotTunnelMode;
  custom_callback_base_url?: string;
}

export interface GrokBot {
  id: string;
  name: string;
  slug: string;
  role: string;
  webhook_url: string;
  has_bearer_token: boolean;
  bearer_token_preview: string;
  default_target_persona_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateGrokBotRequest {
  name: string;
  slug?: string;
  role?: string;
  webhook_url: string;
  bearer_token?: string;
  default_target_persona_id?: string | null;
}

export interface UpdateGrokBotRequest {
  name?: string;
  slug?: string;
  role?: string;
  webhook_url?: string;
  bearer_token?: string;
  clear_bearer_token?: boolean;
  default_target_persona_id?: string | null;
}

export interface AskGrokBotRequest {
  prompt: string;
  payload?: unknown;
  target_persona_id?: string | null;
  wait?: boolean;
  timeout_secs?: number;
}

export type GrokBotRequestStatus = 'pending' | 'completed' | 'failed' | 'expired';

export interface GrokBotRequest {
  id: string;
  bot_id: string;
  bot_name: string;
  prompt: string;
  payload: unknown;
  status: GrokBotRequestStatus;
  answer: string | null;
  summary: string | null;
  response_data: unknown;
  error: string | null;
  target_persona_id: string | null;
  triggered_id: string | null;
  created_at: string;
  expires_at: string;
  completed_at: string | null;
}

export type ServerWsEvent =
  | { type: 'chat:user_message'; payload: ChatMessage }
  | { type: 'chat:updated'; payload: Chat }
  | { type: 'chat:stream_snapshot'; payload: ActiveStreamSnapshot }
  | { type: 'chat:delta'; payload: { chat_id: string; text: string } }
  | { type: 'chat:thought'; payload: { chat_id: string; text: string } }
  | { type: 'chat:tool_call'; payload: { chat_id: string; tool_call: ToolCallRecord } }
  | { type: 'chat:plan'; payload: { chat_id: string; entries: PlanEntry[] } }
  | { type: 'chat:usage'; payload: { chat_id: string; usage: ContextWindowUsage } }
  | { type: 'chat:diff'; payload: { chat_id: string; diff: GitDiffResponse } }
  | { type: 'chat:done'; payload: { chat_id: string; message: ChatMessage | null } }
  | { type: 'chat:error'; payload: { chat_id: string; error: string } }
  | { type: 'permission:requested'; payload: PermissionRequestEvent }
  | { type: 'permission:resolved'; payload: PermissionResolvedEvent }
  | { type: 'approval:requested'; payload: ApprovalRequestRecord }
  | { type: 'approval:resolved'; payload: ApprovalRequestRecord }
  | { type: 'browser:screenshot'; payload: BrowserScreenshot }
  | {
      type: 'skills:updated';
      payload: { agent_id: string; workspace_dir: string; skills: SkillInfo[] };
    }
  | { type: 'usage:claude_updated'; payload: AntigravityUsageResponse }
  | { type: 'terminal:output'; payload: { id: string; data_b64: string } }
  | { type: 'terminal:exit'; payload: { id: string; exit_code: number | null } }
  | { type: 'grok_bot:request'; payload: GrokBotRequest }
  | { type: 'work:updated'; payload: { work_item_id: string | null } }
  /** Flat alias some backend paths may emit; `chat:updated` is the canonical event. */
  | { type: 'chat_updated'; chat?: Chat; payload?: Chat }
  | { type: 'ui_command'; command?: UiCommand; payload?: { command?: UiCommand } | UiCommand };

export interface PickedFile {
  name: string;
  mime: string;
  size: number;
  base64: string;
}

export interface PickedFileRef {
  token: string;
  name: string;
  mime: string;
  size: number;
  isImage: boolean;
}

export type MenuCommand =
  | 'new-chat'
  | 'settings'
  | 'search'
  | 'toggle-sidebar'
  | 'toggle-panel'
  | 'stop-generation'
  | 'setup';

declare global {
  interface Window {
    clankers?: {
      isElectron: boolean;
      getBackendUrl: () => Promise<string>;
      getAuthToken?: () => Promise<string>;
      openExternal: (url: string) => Promise<void>;
      pickFiles: () => Promise<PickedFile[]>;
      pickFileRefs?: () => Promise<PickedFileRef[]>;
      uploadPickedFile?: (token: string) => Promise<Attachment>;
      pickDirectory: () => Promise<string | null>;
      copyText: (text: string) => Promise<void>;
      onMenuCommand?: (callback: (command: MenuCommand) => void) => () => void;
      onViewerOpenUrl?: (callback: (url: string) => void) => () => void;
      saveAttachment?: (opts: {
        url: string;
        filename?: string;
      }) => Promise<{ saved: boolean; path?: string; canceled?: boolean; error?: string }>;
      showItemInFolder?: (filePath: string) => Promise<void>;
      openPath?: (filePath: string) => Promise<{ opened: boolean; error?: string }>;
      copyImageFromUrl?: (url: string) => Promise<{ copied: boolean; error?: string }>;
      getDevBackendStatus?: () => Promise<DevBackendStatus>;
      reloadDevBackend?: () => Promise<DevBackendReloadResult>;
      onDevBackendStatus?: (callback: (status: DevBackendStatus) => void) => () => void;
      getAppUpdateStatus?: () => Promise<AppUpdateStatus>;
      checkForAppUpdate?: () => Promise<AppUpdateStatus>;
      downloadAppUpdate?: () => Promise<AppUpdateStatus>;
      installAppUpdate?: () => Promise<void>;
      onAppUpdateStatus?: (callback: (status: AppUpdateStatus) => void) => () => void;
      platform: string;
    } & ElectronNotificationBridge &
      ElectronQuickEntryBridge;
  }
}

export type AppUpdateState =
  | 'idle'
  | 'checking'
  | 'up-to-date'
  | 'available'
  | 'downloading'
  | 'ready'
  | 'error';

export interface AppUpdateStatus {
  enabled: boolean;
  state: AppUpdateState;
  currentVersion: string;
  latestVersion: string | null;
  /** 0–1 while downloading. */
  progress: number;
  error: string | null;
  releaseUrl: string | null;
  checkedAt: number | null;
}

/** `agent`: at least one tool in this group must be ready. */
export type SetupGroup = 'required' | 'agent' | 'optional';

export type SetupInstallAction =
  | { kind: 'auto'; label: string }
  | { kind: 'link'; label: string; url: string };

export interface SetupTool {
  id: string;
  name: string;
  purpose: string;
  group: SetupGroup;
  installed: boolean;
  ready: boolean;
  version: string | null;
  detail: string;
  install: SetupInstallAction | null;
  can_sign_in: boolean;
  installing: boolean;
  last_error: string | null;
}

export interface SetupStatus {
  ready: boolean;
  homebrew: boolean;
  tools: SetupTool[];
}

export type DevBackendState = 'clean' | 'stale' | 'building' | 'reloading' | 'error';

export interface DevBackendStatus {
  enabled: boolean;
  state: DevBackendState;
  changedFiles: string[];
  error: string | null;
  lastReloadedAt: number | null;
  resumedChats: number;
  resumedWorkers: number;
}

export interface DevBackendReloadResult {
  ok: boolean;
  error?: string;
  resumedChats?: number;
  resumedWorkers?: number;
  status: DevBackendStatus;
}

export interface OsNotificationPayload {
  title: string;
  body: string;
  chatId?: string | null;
}

export interface OsNotificationResult {
  shown: boolean;
  reason?: string;
}

export interface ElectronNotificationBridge {
  notify?: (
    titleOrOpts: string | OsNotificationPayload,
    body?: string,
    chatId?: string | null
  ) => Promise<OsNotificationResult>;
  onNotificationOpenChat?: (callback: (payload: { chatId: string }) => void) => () => void;
}

export interface QuickEntryConfig {
  enabled: boolean;
  shortcut: string;
}

/** What the main process reports back: config plus whether the global shortcut registered. */
export interface QuickEntryStatus extends QuickEntryConfig {
  registered: boolean;
  error: string | null;
  platform: string;
}

export type QuickEntryTarget = 'current' | 'new';

export interface QuickEntrySubmitPayload {
  text: string;
  target: QuickEntryTarget;
}

export interface ElectronQuickEntryBridge {
  getQuickEntryConfig?: () => Promise<QuickEntryStatus>;
  setQuickEntryConfig?: (cfg: Partial<QuickEntryConfig>) => Promise<QuickEntryStatus>;
  toggleQuickEntry?: () => Promise<boolean>;
  submitQuickEntry?: (payload: QuickEntrySubmitPayload) => Promise<boolean>;
  closeQuickEntry?: () => Promise<boolean>;
  onQuickEntrySubmit?: (callback: (payload: QuickEntrySubmitPayload) => void) => () => void;
  onQuickEntryShown?: (callback: () => void) => () => void;
}

/** #1 — a send or agent turn that failed, rendered inline in the chat with Retry. */
export interface SendFailure {
  id: string;
  /** Chat id, or the new-chat draft key when chat creation itself failed. */
  chatId: string;
  /** The persisted user message, when this client knows it. */
  messageId?: string;
  prompt: string;
  attachments?: Attachment[];
  contextItems?: AttachedContextItem[];
  model?: string;
  agentId?: string;
  /** 'agent': the prompt was persisted, so Retry regenerates; 'send': Retry resends the prompt. */
  kind: 'send' | 'agent';
  reason: string;
  timestamp: string;
}

/** #13 — a chat that is running or waiting on the user, across all projects. */
export interface RunningChatEntry {
  chat: Chat;
  projectName: string | null;
  status: 'running' | 'needs_input';
  startedAt: number;
}

/** #14 */
export type TranscriptDetailMode = 'normal' | 'thinking' | 'verbose';

/** #16 */
export type ApprovalScope = 'session' | 'always';
export type PermissionOptionTier = 'once' | 'session' | 'always' | 'deny';

export interface SavedApprovalRule {
  id: string;
  projectId: string;
  projectName: string;
  toolKey: string;
  label: string;
  scope: ApprovalScope;
  createdAt: string;
}

/** #17 */
export interface DiffTurnFilter {
  chatId: string;
  messageId: string;
  files: string[];
  label?: string;
}

export type MarkdownFileSource = 'generated' | 'modified' | 'referenced';

export interface ChatMarkdownFile {
  path: string;
  resolved_path: string;
  display_path: string;
  name: string;
  source: MarkdownFileSource;
  exists: boolean;
  modified_at: string | null;
  byte_size: number | null;
  open_comment_count: number;
  total_comment_count: number;
  message_id: string | null;
}

export interface ChatMarkdownFilesResponse {
  chat_id: string;
  workspace_root: string;
  files: ChatMarkdownFile[];
}

export type FileViewerKind =
  | 'markdown'
  | 'code'
  | 'text'
  | 'json'
  | 'csv'
  | 'image'
  | 'svg'
  | 'html'
  | 'pdf'
  | 'video'
  | 'audio'
  | 'font'
  | 'binary';

export interface FileViewerContent {
  path: string;
  resolved_path: string;
  display_path: string;
  name: string;
  extension: string | null;
  mime: string;
  viewer_kind: FileViewerKind;
  content: string | null;
  raw_url: string;
  modified_at: string | null;
  byte_size: number;
  line_count: number;
  content_hash: string | null;
  is_markdown: boolean;
  supports_comments: boolean;
  truncated: boolean;
  outside_workspace: boolean;
}

export interface MarkdownFileContent {
  path: string;
  resolved_path: string;
  display_path: string;
  name: string;
  content: string;
  modified_at: string | null;
  byte_size: number;
  line_count: number;
  content_hash: string;
  is_markdown: boolean;
  outside_workspace: boolean;
}

export type DocCommentStatus = 'open' | 'sent' | 'resolved';

export interface DocComment {
  id: string;
  chat_id: string;
  file_path: string;
  quote: string;
  heading: string | null;
  block_index: number | null;
  line_start: number | null;
  line_end: number | null;
  body: string;
  status: DocCommentStatus;
  sent_message_id: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateDocCommentInput {
  file_path: string;
  quote?: string;
  heading?: string | null;
  block_index?: number | null;
  line_start?: number | null;
  line_end?: number | null;
  body: string;
}

export interface UpdateDocCommentInput {
  body?: string;
  status?: DocCommentStatus;
  quote?: string;
  heading?: string | null;
  block_index?: number | null;
  line_start?: number | null;
  line_end?: number | null;
}

export interface TerminalSessionInfo {
  id: string;
  chat_id: string | null;
  cwd: string;
  command: string | null;
  status: 'running' | 'exited' | string;
  exit_code: number | null;
  created_at: string;
}

export interface TerminalBufferResponse {
  id: string;
  data_b64: string;
  status: 'running' | 'exited' | string;
  exit_code: number | null;
}

export interface CreateTerminalInput {
  chat_id?: string | null;
  cwd?: string | null;
  initial_command?: string | null;
  cols?: number;
  rows?: number;
}

export interface ClaudeDesktopHandoff {
  id: string;
  title: string;
  prompt: string;
  ticket_code: string | null;
  ticket_url: string | null;
  project_id: string | null;
  source_chat_id: string | null;
  claude_chat_url: string | null;
  artifact_url: string | null;
  archived: boolean;
  created_at: string;
  updated_at: string;
}

export interface CreateClaudeDesktopHandoffInput {
  title: string;
  prompt: string;
  ticket_code?: string | null;
  ticket_url?: string | null;
  project_id?: string | null;
  source_chat_id?: string | null;
  claude_chat_url?: string | null;
  artifact_url?: string | null;
}

export interface UpdateClaudeDesktopHandoffInput {
  title?: string;
  claude_chat_url?: string | null;
  artifact_url?: string | null;
  archived?: boolean;
}

export interface ProjectArtifactHintResponse {
  uses_claude_artifacts: boolean;
  source: string | null;
}
