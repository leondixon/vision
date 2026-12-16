/**
 * TypeScript contract for the Clankers swarm backend (`backend/src/swarm/types.rs`).
 * Field names mirror the Rust serde JSON payloads exactly (snake_case).
 */

export type SwarmBackendKind = 'claude' | 'agy' | 'cursor' | 'mock';
export type SwarmModelFamily = 'claude' | 'gemini' | 'grok' | 'other';
export type SwarmWorkspaceMode = 'inherit' | 'share' | 'branch';
export type SwarmMemberState = 'waiting' | 'working' | 'stopped' | 'killed';
export type SwarmStatus = 'live' | 'done' | 'stopped';
export type SwarmThreadStatus = 'done' | 'in_progress' | 'pending';
export type SwarmEdgeKind = 'spawn' | 'mention';

export interface SwarmTokenUsage {
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
  thinking_tokens: number;
  cost_usd: number;
  turns: number;
}

export interface SwarmMemberActivity {
  kind: string;
  detail: string;
  updated_at: string;
}

export interface SwarmMember {
  name: string;
  role: string;
  group_name: string | null;
  added_by: string;
  backend: SwarmBackendKind;
  model: string;
  effort: string | null;
  family: SwarmModelFamily;
  workspace_mode: SwarmWorkspaceMode;
  workspace_path: string;
  git_branch: string | null;
  state: SwarmMemberState;
  session_id: string | null;
  channels: string[];
  default_channel: string;
  mentions_only: boolean;
  last_read_seq: number;
  last_post_seq: number | null;
  last_post_at: string | null;
  last_error: string | null;
  quota_exhausted: boolean;
  activity: SwarmMemberActivity | null;
  usage: SwarmTokenUsage;
  created_at: string;
  updated_at: string;
}

export interface SwarmChannel {
  name: string;
  topic: string;
  created_by: string;
  archived: boolean;
  subscribers: string[];
  created_at: string;
}

export interface SwarmScreenshotRef {
  seq: number;
  author: string;
  path: string;
  caption: string;
  created_at: string;
}

export interface SwarmBoardMessage {
  seq: number;
  channel: string;
  author: string;
  text: string;
  mentions: string[];
  channel_mentions: string[];
  seq_refs: number[];
  is_done: boolean;
  is_stall: boolean;
  screenshots: SwarmScreenshotRef[];
  created_at: string;
}

export interface SwarmPlanGoal {
  title: string;
  line: string;
}

export interface SwarmPlanThread {
  id: string;
  title: string;
  goal: string;
  tasks: string[];
}

export interface SwarmPlan {
  goal: SwarmPlanGoal;
  /** member name -> task description */
  tasks: Record<string, string>;
  threads: SwarmPlanThread[];
}

export interface SwarmLiveStatus {
  text: string;
  updated_at: string;
}

export interface SwarmMeta {
  id: string;
  title: string;
  repo_root: string;
  chat_id: string | null;
  status: SwarmStatus | string;
  live_status?: SwarmLiveStatus | null;
  head_seq: number;
  active_members: number;
  created_at: string;
  updated_at: string;
}

export interface SwarmTaskProgress {
  member: string;
  description: string;
  done: boolean;
  state: SwarmMemberState | null;
  last_done_seq: number | null;
}

export interface SwarmThreadProgress {
  id: string;
  title: string;
  goal: string;
  status: SwarmThreadStatus | string;
  done_count: number;
  total_count: number;
  tasks: SwarmTaskProgress[];
}

export interface SwarmTeamCard {
  name: string;
  role: string;
  backend: SwarmBackendKind;
  model: string;
  family: SwarmModelFamily;
  state: SwarmMemberState;
  summary: string;
  activity: SwarmMemberActivity | null;
}

export interface SwarmOverview {
  title: string;
  status: SwarmStatus | string;
  live_status?: SwarmLiveStatus | null;
  goal: SwarmPlanGoal;
  tasks_done: number;
  tasks_total: number;
  threads: SwarmThreadProgress[];
  team: SwarmTeamCard[];
  screenshots: SwarmScreenshotRef[];
  board_count: number;
  active_member_count: number;
}

export interface SwarmGraphNode {
  id: string;
  label: string;
  role: string;
  backend: SwarmBackendKind;
  model: string;
  family: SwarmModelFamily;
  state: SwarmMemberState;
  added_by: string;
  group_name: string | null;
  post_count: number;
}

export interface SwarmGraphEdge {
  from: string;
  to: string;
  kind: SwarmEdgeKind | string;
  count: number;
  last_seq: number | null;
}

export interface SwarmGraph {
  nodes: SwarmGraphNode[];
  edges: SwarmGraphEdge[];
}

export interface SwarmModelInfo {
  id: string;
  display_name: string;
  backend: SwarmBackendKind;
  family: SwarmModelFamily;
  effort: string | null;
  pool: string;
  quota_remaining: string | null;
  quota_resets: string | null;
  available: boolean;
  notes: string | null;
}

export interface SwarmQuotaPoolStatus {
  pool: string;
  backend: SwarmBackendKind;
  five_hour_remaining: string | null;
  five_hour_resets: string | null;
  weekly_remaining: string | null;
  weekly_resets: string | null;
  exhausted: boolean;
}

export interface SwarmModelsResponse {
  models: SwarmModelInfo[];
  pools: SwarmQuotaPoolStatus[];
}

export interface SwarmSnapshot {
  meta: SwarmMeta;
  overview: SwarmOverview;
  plan: SwarmPlan;
  members: SwarmMember[];
  channels: SwarmChannel[];
  board: SwarmBoardMessage[];
  graph: SwarmGraph;
}

// ---------------------------------------------------------------------------
// Events (`swarm:event` over /api/ws; serde tag = "type", snake_case)
// ---------------------------------------------------------------------------

export type SwarmEvent =
  | { type: 'title_updated'; title: string }
  | { type: 'plan_updated'; plan: SwarmPlan; overview: SwarmOverview }
  | { type: 'board_post'; message: SwarmBoardMessage }
  | { type: 'member_added'; member: SwarmMember }
  | {
      type: 'member_state';
      name: string;
      state: SwarmMemberState;
      last_error: string | null;
      quota_exhausted: boolean;
    }
  | { type: 'member_activity'; name: string; activity: SwarmMemberActivity }
  | {
      type: 'member_model_changed';
      name: string;
      backend: SwarmBackendKind;
      model: string;
      effort: string | null;
      reason: string | null;
    }
  | { type: 'member_usage'; name: string; usage: SwarmTokenUsage }
  | { type: 'channel_created'; channel: SwarmChannel }
  | { type: 'channel_updated'; channel: SwarmChannel }
  | { type: 'stall_alert'; seq: number; target: string; reason: string }
  | { type: 'quota_warning'; member: string; pool: string; detail: string }
  | { type: 'swarm_status'; status: SwarmStatus | string }
  | { type: 'live_status_updated'; live_status: SwarmLiveStatus | null };

export interface SwarmEventPayload {
  swarm_id: string;
  event: SwarmEvent;
}

/** Full WS frame as broadcast by the backend EventHub. */
export interface SwarmWsEventFrame {
  type: 'swarm:event';
  payload: SwarmEventPayload;
}

/** Client -> server WS frame payload for `swarm:post`. */
export interface SwarmPostWsPayload {
  swarm_id: string;
  author?: string;
  text: string;
  channel?: string | null;
}

// ---------------------------------------------------------------------------
// Request / response payloads
// ---------------------------------------------------------------------------

export interface CreateSwarmRequest {
  id?: string;
  title?: string;
  repo_root?: string;
  chat_id?: string;
  stall_secs?: number;
}

export interface AddSwarmMemberRequest {
  name: string;
  brief: string;
  backend?: SwarmBackendKind;
  model?: string;
  effort?: string;
  workspace?: SwarmWorkspaceMode;
  channels?: string[];
  n?: number;
  tasks?: string[];
  fork?: string;
  added_by?: string;
  role?: string;
}

export interface AddSwarmMemberResponse {
  members: SwarmMember[];
  posts: SwarmBoardMessage[];
}

export interface PostBoardMessageRequest {
  author?: string;
  text: string;
  channel?: string | null;
}

export interface SwitchSwarmModelRequest {
  model: string;
  backend?: SwarmBackendKind;
  effort?: string;
  reason?: string;
  caller?: string;
}

export interface CreateSwarmChannelRequest {
  name: string;
  topic?: string;
  caller?: string;
}

export interface SwarmBoardQuery {
  since?: number;
  seqs?: number[];
  channel?: string;
  author?: string;
  search?: string;
  limit?: number;
  as?: string;
}

export interface SwarmBoardResponse {
  head_seq: number;
  messages: SwarmBoardMessage[];
}

export interface SwarmMembersResponse {
  head_seq: number;
  members: SwarmMember[];
}

export type SwarmSubTab = 'overview' | 'board' | 'members' | 'graph';

/** Cross-tab deep link consumed (then cleared) by the Board tab. */
export interface SwarmBoardFocus {
  seq?: number;
  author?: string;
}

/** Display state: a member state, or `attention` when it needs a human (error, quota, stall). */
export type SwarmVisualState = SwarmMemberState | 'attention';

export type SwarmMembersFilter = 'all' | 'attention';
