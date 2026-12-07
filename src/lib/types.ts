export type BotShape =
  | 'circle'
  | 'cloud'
  | 'square'
  | 'clover'
  | 'flower'
  | 'heart'
  | 'splat'
  | 'droplet'
  | 'bean'
  | 'triangle'
  | 'pentagon'
  | 'star'
  | 'hexagon';

export interface Bot {
  id: string;
  name: string;
  shape: BotShape | string;
  color: string;
  description: string;
  system_prompt: string;
  role: 'chief_of_staff' | 'specialist' | string;
  provider: string | null;
  model: string | null;
  working_dir: string | null;
  antigravity_model?: string | null;
  rex_command?: string | null;
  rex_model?: string | null;
  rex_effort?: string | null;
  is_private: boolean;
  pinned: boolean;
  section: string | null;
  hidden: boolean;
  unread_count: number;
  voice: string;
  voice_speed: string;
  language: string;
  computer_status: 'asleep' | 'awake' | string;
  computer_target?: 'local' | 'cloud' | string;
  last_message_preview: string;
  last_message_at: string;
  created_at: string;
  updated_at: string;
}

export interface CreateBotReq {
  name: string;
  shape: string;
  color: string;
  description?: string;
  system_prompt?: string;
  role?: string;
  provider?: string | null;
  model?: string | null;
  working_dir?: string | null;
  antigravity_model?: string | null;
  rex_command?: string | null;
  rex_model?: string | null;
  rex_effort?: string | null;
  is_private?: boolean;
  section?: string | null;
}

export interface UpdateBotReq {
  name?: string;
  shape?: string;
  color?: string;
  description?: string;
  system_prompt?: string;
  role?: string;
  provider?: string | null;
  model?: string | null;
  working_dir?: string | null;
  antigravity_model?: string | null;
  rex_command?: string | null;
  rex_model?: string | null;
  rex_effort?: string | null;
  is_private?: boolean;
  pinned?: boolean;
  section?: string | null;
  hidden?: boolean;
  unread_count?: number;
  voice?: string;
  voice_speed?: string;
  language?: string;
  computer_target?: 'local' | 'cloud' | string;
  [key: string]: unknown;
}

export interface Attachment {
  id: string;
  filename: string;
  original_name: string;
  mime: string;
  size: number;
  url: string;
  is_image: boolean;
  source: 'user' | 'bot' | string;
  created_at: string;
}

export interface CardOption {
  letter: string;
  label: string;
  is_other?: boolean;
}

export interface InteractiveCard {
  question: string;
  options: CardOption[];
  answered_index: number | null;
  dismissed: boolean;
}

export interface Reaction {
  emoji: string;
  count: number;
}

export interface ThreadRef {
  thread_id: string;
  slug: string;
  title: string;
  topic: string;
  participant_ids: string[];
}

export type ArtifactScopeType = 'thread' | 'bot' | 'global';

export type ArtifactKind =
  | 'website'
  | 'markdown'
  | 'html'
  | 'svg'
  | 'code'
  | 'json'
  | 'text'
  | 'file';

export type ArtifactSourceType =
  | 'url'
  | 'inline'
  | 'file'
  | 'directory'
  | 'attachment';

export interface Artifact {
  id: string;
  scope_type: ArtifactScopeType | string;
  scope_id: string | null;
  message_id: string | null;
  created_by_bot_id: string | null;
  title: string;
  kind: ArtifactKind | string;
  source_type: ArtifactSourceType | string;
  url: string | null;
  file_path: string | null;
  content: string | null;
  language: string | null;
  preview_token: string;
  preview_url: string | null;
  pinned: boolean;
  truncated?: boolean;
  file_size?: number | null;
  created_at: string;
  updated_at: string;
}

export interface CreateArtifactRequest {
  scope_type: ArtifactScopeType | string;
  scope_id?: string | null;
  message_id?: string | null;
  created_by_bot_id?: string | null;
  title: string;
  kind: ArtifactKind | string;
  source_type: ArtifactSourceType | string;
  url?: string | null;
  file_path?: string | null;
  content?: string | null;
  language?: string | null;
  pinned?: boolean;
}

export interface WorkspaceRootInfo {
  label: string;
  path: string;
  source: 'project' | 'bot_working_dir' | 'acp_working_dir' | string;
}

export interface WorkspaceFileEntry {
  name: string;
  path: string;
  rel_path: string;
  is_dir: boolean;
  size: number;
  has_index_html?: boolean;
}

export interface WorkspaceFilesResponse {
  roots: WorkspaceRootInfo[];
  active_root: string | null;
  subpath: string;
  entries: WorkspaceFileEntry[];
}

export interface ViewerTab {
  id: string;
  type: 'url' | 'artifact' | 'attachment' | 'rex';
  title: string;
  url?: string;
  artifact?: Artifact;
  attachment?: Attachment;
  rexThreadId?: string;
  rexBlockLabel?: string;
}

export interface Message {
  id: string;
  bot_id: string;
  role: 'user' | 'assistant';
  content: string;
  reply_to_id: string | null;
  attachments: Attachment[];
  artifacts?: Artifact[];
  card: InteractiveCard | null;
  reactions: Reaction[];
  thread_ref?: ThreadRef | null;
  request_id: string;
  created_at: string;
}

export interface Routine {
  id: string;
  bot_id: string;
  title: string;
  schedule_label: string;
  prompt: string;
  enabled: boolean;
  interval_minutes: number;
  last_run_at: string | null;
  created_at: string;
}

export interface Skill {
  id: string;
  bot_id: string;
  name: string;
  description: string;
  instructions: string;
  enabled: boolean;
  created_at: string;
}

export type LessonPolarity = 'positive' | 'negative';

export interface BotLesson {
  id: string;
  bot_id: string | null;
  project_id?: string | null;
  polarity: LessonPolarity | string;
  lesson: string;
  category: string;
  source_message_id: string | null;
  source_thread_id: string | null;
  source_excerpt: string;
  enabled: boolean;
  applied_count: number;
  created_at: string;
  updated_at: string;
}

export interface CreateLessonReq {
  bot_id?: string | null;
  project_id?: string | null;
  polarity?: LessonPolarity | string;
  lesson: string;
  category?: string;
  source_message_id?: string | null;
  source_thread_id?: string | null;
  source_excerpt?: string;
  enabled?: boolean;
}

export interface UpdateLessonReq {
  bot_id?: string | null;
  project_id?: string | null;
  polarity?: LessonPolarity | string;
  lesson?: string;
  category?: string;
  enabled?: boolean;
}

export interface EvalRegressionItem {
  code: string;
  severity: string;
  entity_id: string | null;
  message: string;
}

export interface EvalSummaryResponse {
  project_id: string | null;
  project_name: string | null;
  total_threads: number;
  total_messages: number;
  total_decisions: number;
  open_decisions: number;
  resolved_decisions: number;
  decision_resolution_rate: number;
  total_lessons: number;
  active_lessons: number;
  positive_lessons: number;
  negative_lessons: number;
  positive_lesson_ratio: number;
  regressions_count: number;
  regressions: EvalRegressionItem[];
}

export interface Connector {
  id: string;
  bot_id: string | null;
  app_id: string;
  name: string;
  subtitle: string;
  category: string;
  icon_key: string;
  connected: boolean;
  has_credentials?: boolean;
}

export interface VaultEntry {
  id: string;
  bot_id: string | null;
  label: string;
  url: string;
  username: string;
  password: string;
  created_at: string;
}

export interface AppSettings {
  user_name: string;
  user_email: string;
  user_initials: string;
  theme: string;
  accent: string;
  language: string;
  spellcheck: boolean;
  send_with_cmd_enter: boolean;
  microphone: string;
  hardware_acceleration: boolean;
  execution_mode: string;
  route_traffic: boolean;
  read_texts: boolean;
  send_texts: boolean;
  antigravity_cli_path: string;
  antigravity_model: string;
  antigravity_working_dir: string;
  antigravity_permission_mode: string;
  claude_cli_path: string;
  claude_model: string;
  claude_permission_mode: string;
  rex_cli_path: string;
  rex_server: string;
  rex_enabled: boolean;
  cloud_computer_provider: 'none' | 'gcp_vm' | 'remote_host' | string;
  cloud_computer_url: string;
  cloud_computer_token: string;
  cloud_gcp_project: string;
  cloud_gcp_zone: string;
  cloud_gcp_instance: string;
  cloud_gcp_machine_type: string;
  cloud_auto_sleep_mins: number;
  cloud_monthly_budget_usd: number;
  gemini_api_key: string;
  gemini_teach_model: string;
  weekly_usage_pct: number;
  messages_sent: number;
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

export interface ThreadParticipant {
  bot_id: string;
  name: string;
  shape: string;
  color: string;
  role: string;
  provider: string | null;
  is_lead: boolean;
  joined_at: string;
}

export interface WorkingBot {
  id: string;
  bot_id: string | null;
  name: string;
  shape: string;
  color: string;
  provider: string | null;
  status: 'working' | 'waiting' | string;
  activity?: string | null;
}

export interface TeamMember {
  bot_id: string;
  name: string;
  shape: string;
  color: string;
  role: string;
}

export interface Project {
  id: string;
  name: string;
  description: string;
  path: string;
  color: string;
  created_at: string;
  updated_at: string;
}

export interface Team {
  id: string;
  name: string;
  description: string;
  color: string;
  members: TeamMember[];
  projects?: Project[];
  created_at: string;
  updated_at: string;
}

export interface ThreadDecision {
  id: string;
  thread_id: string;
  side_thread_id: string | null;
  source_message_id: string | null;
  title: string;
  summary: string;
  status: 'open' | 'resolved' | string;
  resolution: string;
  sub_thread_id: string | null;
  message_count: number;
  category?: 'product' | 'technical' | string;
  refines_layer?: 'goal' | 'product' | 'technical' | null;
  refines_section?: string | null;
  proposed_change?: string | null;
  created_at: string;
  updated_at: string;
  resolved_at: string | null;
}

export interface WorkflowTask {
  id: string;
  title: string;
  status: 'pending' | 'in_progress' | 'done' | 'needs_input' | 'failed' | string;
  owner_bot_id?: string | null;
  owner_bot_name?: string | null;
}

export interface ThreadWorkflow {
  stage: 'intake' | 'grilling' | 'spec_review' | 'implementing' | 'done' | string;
  goal: string;
  context_summary: string;
  difficulty: 'simple' | 'moderate' | 'complex' | string;
  risk: 'low' | 'medium' | 'high' | string;
  needs_grill: boolean;
  rationale: string;
  recommended_team_id: string | null;
  recommended_team_name: string | null;
  recommended_bot_ids: string[];
  recommended_bot_names: string[];
  team_applied: boolean;
  spec_markdown: string;
  spec_message_id: string | null;
  spec_approved_at: string | null;
  goal_version?: number;
  last_refined_note?: string | null;
  last_refined_section?: string | null;
  last_refined_at?: string | null;
  product_promoted_at?: string | null;
  technical_promoted_at?: string | null;
  auto_thread_title?: string | null;
  tasks?: WorkflowTask[];
  updated_at: string;
}

export interface Thread {
  id: string;
  title: string;
  slug: string;
  topic: string;
  status: 'active' | 'resolved' | 'archived' | string;
  execution_mode?: 'orchestrated' | string;
  acp_working_dir?: string | null;
  rex_session_label?: string | null;
  workflow?: ThreadWorkflow | null;
  projects?: Project[];
  created_by_bot_id: string | null;
  origin_message_id: string | null;
  parent_thread_id?: string | null;
  parent_message_id?: string | null;
  decision_id?: string | null;
  decision_count?: number;
  open_decision_count?: number;
  side_thread_count?: number;
  message_count?: number;
  pinned: boolean;
  unread_count: number;
  last_message_preview: string;
  last_message_at: string;
  created_at: string;
  updated_at: string;
  participants: ThreadParticipant[];
}

export interface ThreadMessage {
  id: string;
  thread_id: string;
  sender_type: 'user' | 'bot' | 'system' | string;
  sender_bot_id: string | null;
  sender_name: string;
  sender_shape: string | null;
  sender_color: string | null;
  sender_provider: string | null;
  content: string;
  reply_to_id: string | null;
  mentions: string[];
  attachments: Attachment[];
  artifacts?: Artifact[];
  reactions: Reaction[];
  metadata: Record<string, any> | null;
  request_id: string;
  created_at: string;
  side_thread_id?: string | null;
  side_thread_reply_count?: number;
  decision_count?: number;
  open_decision_count?: number;
}

export interface LibraryResponse {
  private_files: Attachment[];
  bot_files: Attachment[];
}

export interface SearchMessageHit {
  message_id: string;
  bot_id: string;
  bot_name: string;
  bot_shape: string;
  bot_color: string;
  snippet: string;
  created_at: string;
}

export interface SearchThreadMessageHit {
  message_id: string;
  thread_id: string;
  thread_title: string;
  thread_slug: string;
  sender_name: string;
  snippet: string;
  created_at: string;
}

export interface SearchResults {
  bots: Bot[];
  messages: SearchMessageHit[];
  threads?: Thread[];
  thread_messages?: SearchThreadMessageHit[];
}

export interface ComputerLog {
  id: string;
  bot_id: string;
  command: string;
  working_dir: string;
  status: 'pending_approval' | 'running' | 'completed' | 'failed' | 'rejected' | string;
  exit_code: number | null;
  stdout: string;
  stderr: string;
  created_at: string;
  completed_at: string | null;
}

export interface ComputerFileEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
}

export interface ComputerFileResponse {
  path: string;
  content: string;
  truncated: boolean;
}

export interface ProviderModelOption {
  id: string;
  name: string;
  provider: string;
  is_default?: boolean;
}

export interface ProviderModelsGroup {
  provider: string;
  available: boolean;
  source: string;
  current_model_id: string | null;
  models: ProviderModelOption[];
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
  window: '5h' | 'weekly' | string;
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

export interface ComputerStateResponse {
  bot_id: string;
  status: string;
  working_dir: string;
  execution_mode: string;
  logs: ComputerLog[];
  files: ComputerFileEntry[];
  pending_count: number;
  target?: 'local' | 'cloud' | string;
  cloud_provider?: string | null;
  cloud_error?: string | null;
}

export interface CloudUsageSummary {
  month_hours: number;
  estimated_cost_usd: number;
  budget_usd: number;
  remaining_usd: number;
  hourly_rate_usd: number;
  active_since: string | null;
}

export interface CloudHostInfo {
  host: string;
  platform: string;
  uptime_secs: number;
  idle_secs: number;
  playwright_available: boolean;
  auto_sleep_mins: number;
}

export interface CloudComputerStatusResponse {
  provider: 'none' | 'gcp_vm' | 'remote_host' | string;
  state: 'unconfigured' | 'asleep' | 'awake' | 'unreachable' | string;
  gcloud_installed: boolean;
  gcloud_account: string | null;
  vm_status: string | null;
  vm_external_ip: string | null;
  host_info: CloudHostInfo | null;
  provision_command: string;
  remote_launch_command: string;
  usage: CloudUsageSummary;
  detail: string;
}

export interface CloudTestResponse {
  ok: boolean;
  message: string;
  host_info: CloudHostInfo | null;
}

export interface BotMember {
  id: string;
  bot_id: string;
  name: string;
  email: string;
  role: 'member' | 'manager' | string;
  created_at: string;
}

export interface TeachTaskReq {
  name: string;
  description?: string;
  steps?: string[];
  create_routine?: boolean;
  schedule_label?: string | null;
  interval_minutes?: number | null;
}

export interface TeachTaskResponse {
  skill: Skill;
  routine: Routine | null;
}

export interface MacAppStatus {
  app_id: string;
  name: string;
  connected: boolean;
  supported: boolean;
  detail: string;
}

export interface MacQueryResponse {
  ok: boolean;
  app: string;
  items: string[];
  detail: string;
}

export interface ThreadThinkingBotSnapshot {
  bot_id: string;
  bot_name: string;
  bot_shape: string;
  bot_color: string;
  bot_provider: string | null;
}

export interface ActiveRunSummary {
  id: string;
  scope_type: 'thread' | 'bot' | string;
  scope_id: string;
  status: string;
  trigger_message_id: string | null;
  active_bot_id: string | null;
  active_bot_name: string | null;
  active_activity: string | null;
  working_bots: WorkingBot[];
  thinking_bot: ThreadThinkingBotSnapshot | null;
  streaming_text: string;
  attempt_count: number;
  created_at: string;
  updated_at: string;
}

export interface ActionCardItem {
  id: string;
  kind: 'decision' | 'status' | 'outcome' | string;
  thread_id: string;
  thread_slug: string;
  thread_title: string;
  decision_id: string | null;
  message_id: string | null;
  sub_thread_id: string | null;
  side_thread_id: string | null;
  title: string;
  content: string;
  status: string;
  resolved: boolean;
  resolution: string;
  reply_count: number;
  sender_bot_id: string | null;
  sender_name: string;
  sender_shape: string | null;
  sender_color: string | null;
  created_at: string;
  updated_at: string;
}

export interface AgentTaskItem {
  id: string;
  bot_id: string;
  thread_id: string;
  thread_slug: string;
  thread_title: string;
  status: 'in_progress' | 'needs_input' | 'done' | 'failed' | string;
  title: string;
  summary: string;
  detail: string;
  decision_id: string | null;
  message_id: string | null;
  created_at: string;
}

export type PrGuideMode = 'auto' | 'working_tree' | 'branch';
export type PrGuideFileRole =
  | 'api'
  | 'database'
  | 'security'
  | 'integration'
  | 'logic'
  | 'ui'
  | 'test'
  | 'docs'
  | 'config';
export type PrGuideImportance = 'critical' | 'high' | 'medium' | 'low';

export interface PrGuideThreadContext {
  thread_id: string;
  slug: string;
  title: string;
  goal: string | null;
  stage: string | null;
}

export interface PrGuideRoot {
  label: string;
  path: string;
  source: string;
  is_git_repo: boolean;
}

export interface PrGuideHunkItem {
  index: number;
  header: string;
  context: string;
  old_start: number;
  new_start: number;
  line_count: number;
  additions: number;
  deletions: number;
  importance: 'key' | 'supporting';
  score: number;
  category: string;
  reason: string;
  diff: string;
}

export interface PrGuideFileItem {
  path: string;
  status: 'added' | 'modified' | 'deleted' | 'renamed' | 'untracked';
  role: PrGuideFileRole;
  group_id: string;
  group_title: string;
  importance: PrGuideImportance;
  focus_tier?: 'key' | 'supporting';
  score: number;
  additions: number;
  deletions: number;
  reason: string;
  signals: string[];
  symbols: string[];
  is_test?: boolean;
  is_generated?: boolean;
  key_hunk_count?: number;
  total_hunk_count?: number;
  commit_count?: number;
  key_commit_count?: number;
  key_changes?: string[];
}

export interface PrGuideFeatureGroup {
  id: string;
  title: string;
  description: string;
  summary: string;
  explanation?: string;
  kind: 'feature' | 'infrastructure' | 'docs';
  file_count: number;
  key_file_count?: number;
  high_impact_count: number;
  additions: number;
  deletions: number;
  files: PrGuideFileItem[];
}

export interface PrGuideSummary {
  total_files: number;
  key_files?: number;
  important_files: number;
  total_additions: number;
  total_deletions: number;
  implementation_additions?: number;
  implementation_deletions?: number;
  review_minutes: number;
  focused_review_minutes?: number;
}

export interface PrGuideCommitItem {
  sha: string;
  short_sha: string;
  subject: string;
  committed_at: string;
  category: string;
  importance: 'key' | 'supporting' | string;
  file_count: number;
  additions: number;
  deletions: number;
}

export interface GuideUpdateFile {
  path: string;
  status: string;
  additions: number;
  deletions: number;
  summary: string;
  importance: string;
}

export interface GuideUpdateEntry {
  id: string;
  revision: number;
  title: string;
  is_initial: boolean;
  summary: string;
  created_at: string;
  head_sha: string | null;
  commits: PrGuideCommitItem[];
  files: GuideUpdateFile[];
  reviewed: boolean;
}

export interface GuideDocState {
  doc_id: string;
  doc_path: string;
  display_path: string;
  repo_name: string;
  branch: string;
  created_at: string;
  updated_at: string;
  update_count: number;
  unreviewed_update_count: number;
  newly_appended: boolean;
  last_head_sha: string | null;
  covered_commit_count: number;
  reviewed_paths: string[];
  reviewed_update_ids: string[];
  updates: GuideUpdateEntry[];
  markdown: string;
}

export interface PrGuideResponse {
  roots: PrGuideRoot[];
  active_root: string | null;
  repo_name: string | null;
  is_git_repo: boolean;
  branch: string | null;
  base_ref: string | null;
  requested_mode: PrGuideMode;
  effective_mode: 'working_tree' | 'branch';
  dirty_count: number;
  thread_context: PrGuideThreadContext | null;
  overview: string;
  summary: PrGuideSummary;
  must_review: PrGuideFileItem[];
  groups: PrGuideFeatureGroup[];
  commits?: PrGuideCommitItem[];
  generated_at: string;
  guide_doc?: GuideDocState | null;
}

export interface PrGuideFileCommit {
  sha: string;
  short_sha: string;
  subject: string;
  committed_at: string;
  category: string;
  importance: 'key' | 'supporting' | string;
  additions: number;
  deletions: number;
  diff: string;
  hunks: PrGuideHunkItem[];
  key_hunk_count: number;
  total_hunk_count: number;
}

export interface PrGuideDiffResponse {
  path: string;
  status: string;
  additions: number;
  deletions: number;
  diff: string;
  truncated: boolean;
  hunks?: PrGuideHunkItem[];
  key_hunk_count?: number;
  total_hunk_count?: number;
  commits?: PrGuideFileCommit[];
  key_commit_count?: number;
  total_commit_count?: number;
}

export interface PrGuideQaTurn {
  question: string;
  answer: string;
}

export interface PrGuideAskRequest {
  scope_type?: 'global' | 'thread' | 'bot';
  scope_id?: string | null;
  root?: string | null;
  mode?: PrGuideMode;
  path: string;
  side?: 'old' | 'new';
  line?: number;
  code_snippet?: string;
  hunk_diff?: string;
  question: string;
  history?: PrGuideQaTurn[];
}

export interface PrGuideAskResponse {
  answer: string;
  path: string;
  line: number;
}

export interface UpdatesResponse {
  server_time: string;
  updated_bots: Bot[];
  updated_threads: Thread[];
  pending_approvals: number;
  active_runs?: ActiveRunSummary[];
}

export interface RexStatusResponse {
  available: boolean;
  cli_path: string | null;
  version: string | null;
  server_running: boolean;
  api_revision: number | null;
  session_count: number;
  tailscale_state: string | null;
  server_target: string | null;
  skill_status: string | null;
  error: string | null;
}

export interface RexProgramStatus {
  state: 'idle' | 'working' | 'done' | 'blocked' | 'error' | string;
  kind: 'permission' | 'question' | 'auth' | string | null;
  title: string | null;
  msg: string | null;
  app: string | null;
  progress: number | null;
  updated_at: string | null;
}

export interface RexBlockInfo {
  block_id: string;
  label: string;
  flavor: string;
  bot_id: string | null;
  bot_name: string | null;
  status: RexProgramStatus;
  ports: number[];
}

export interface RexThreadState {
  available: boolean;
  session_label: string;
  session_id: string | null;
  blocks: RexBlockInfo[];
  error: string | null;
}

export interface RexCaptureResponse {
  session_label: string;
  block_label: string;
  format: 'text' | 'html' | string;
  content: string;
  status: RexProgramStatus;
}

export interface RexSendReq {
  target_label: string;
  text: string;
  press_enter?: boolean;
  from_bot_id?: string | null;
  from_label?: string | null;
  record_in_thread?: boolean;
  wait_for_idle?: boolean;
}

export interface RexSendResponse {
  ok: boolean;
  delivered: boolean;
  queued: boolean;
  message: ThreadMessage | null;
  error: string | null;
}

export interface RexSpawnBlockReq {
  label: string;
  command: string;
  cwd?: string | null;
  bot_id?: string | null;
}

export interface RexKeyReq {
  key: string;
}

export interface RexSkillSetupResponse {
  ok: boolean;
  output: string;
}

export interface ElectronWebviewElement extends HTMLElement {
  src: string;
  partition: string;
  goBack: () => void;
  goForward: () => void;
  canGoBack: () => boolean;
  canGoForward: () => boolean;
  reload: () => void;
  stop: () => void;
  loadURL: (url: string) => Promise<void> | void;
  getURL: () => string;
  getTitle: () => string;
}

declare global {
  interface Window {
    clankers?: {
      isElectron?: boolean;
      getBackendUrl: () => Promise<string>;
      getAuthToken?: () => Promise<string>;
      openExternal?: (url: string) => Promise<boolean>;
      openRexApp?: () => Promise<boolean>;
      openNewWindow: (target?: string | { botId?: string; threadId?: string }) => Promise<boolean>;
      pickFiles: () => Promise<Array<{ name: string; mime: string; size: number; base64: string }>>;
      pickDirectory?: () => Promise<string | null>;
      copyText: (text: string) => Promise<boolean>;
      notify?: (title: string, body: string) => Promise<boolean>;
      getAppVersion?: () => Promise<string>;
      getDeviceInfo?: () => Promise<{
        hostname: string;
        platform: string;
        arch: string;
        osVersion: string;
      }>;
      onNavCommand?: (cb: (dir: 'back' | 'forward') => void) => () => void;
      onViewerOpenUrl?: (cb: (url: string) => void) => () => void;
      platform: string;
    };
  }
}

export const REX_EFFORT_LEVELS = ['low', 'medium', 'high', 'xhigh', 'max'] as const;
