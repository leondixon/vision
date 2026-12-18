import type { AttachedContextItem, ToolCallRecord } from './types';

export type TeamBrainMode = 'local' | 'remote';
export type TeamConnectionStatus = 'connected' | 'connecting' | 'disconnected' | 'error';
export type TeamCardStatus = 'pending' | 'started' | 'dismissed' | 'approved';
export type TeamCardActionType = 'start_chat' | 'open_chat' | 'open_url' | 'confirm';
export type PersonaRuntime = 'llm' | 'acp' | 'cursor';
export type PersonaRoutingMode = 'auto' | 'pinned';
export type TeamRouteIntent = 'quick_chat' | 'tool_action' | 'deep_reasoning' | 'delegate_work' | 'pinned';
export type TeamRouteSource = 'llm' | 'heuristic' | 'pinned';
export type TeamTriggerStatus = 'queued' | 'running' | 'done' | 'failed';
export type TeamCardKind = 'linear' | 'pr' | 'qa' | 'chat';
export type PersonaStatus = 'online' | 'idle' | 'running';
export type TeamChatOutcomeStatus = 'started' | 'active' | 'completed' | 'blocked';
export type TeamEventSubscription = 'linear.issue' | 'chat.completed' | 'grok_bot.reply';

export const TEAM_EVENT_SUBSCRIPTIONS: readonly TeamEventSubscription[] = [
  'linear.issue',
  'chat.completed',
  'grok_bot.reply'
];

export interface TeamBrainConfig {
  mode: TeamBrainMode;
  remoteUrl: string;
  authToken: string;
}

export interface TeamPersona {
  id: string;
  name: string;
  role: string;
  initials: string;
  accent: string;
  /** Robot avatar id (see robotAvatars.ts); null falls back to a deterministic default. */
  avatar?: string | null;
  status: PersonaStatus;
  systemPrompt: string;
  enabled: boolean;
  scheduleMinutes: number;
  /** 5-field cron expression evaluated in UTC; takes the place of scheduleMinutes when set. */
  cronExpr: string | null;
  eventSubscriptions: TeamEventSubscription[];
  sources: string[];
  lastRunAt: string | null;
  isBuiltin: boolean;
  runtime: PersonaRuntime;
  /** AgentRegistry id; only meaningful when runtime is 'acp'. */
  agentId: string | null;
  model: string | null;
  /** 'auto' lets the backend router pick agent/model per message; agentId/model become the fallback. */
  routingMode: PersonaRoutingMode;
  workspaceDir: string;
  lastError: string | null;
}

/** How the backend router dispatched a single persona turn. */
export interface TeamTurnRoute {
  // `(string & {})` keeps literal autocompletion while tolerating intents added server-side later.
  intent: TeamRouteIntent | (string & {});
  agentId: string | null;
  model: string | null;
  reason: string;
  source: TeamRouteSource | (string & {});
}

export interface TeamActionCard {
  id: string;
  messageId: string;
  kind: TeamCardKind;
  refCode: string;
  title: string;
  summary: string;
  tags: string[];
  suggestedPrompt: string;
  contextItem?: AttachedContextItem | null;
  status: TeamCardStatus;
  startedChatId?: string | null;
  actionType: TeamCardActionType;
  actionLabel: string | null;
  projectId: string | null;
  branch: string | null;
  /** null means "use the project default". */
  useWorktree: boolean | null;
  agentId: string | null;
  model: string | null;
  url: string | null;
  /** Target chat for open_chat cards. */
  chatId: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface TeamTrigger {
  id: string;
  personaId: string;
  source: string;
  event: string;
  payload: unknown;
  dedupeKey: string | null;
  status: TeamTriggerStatus;
  error: string | null;
  messageId: string | null;
  createdAt: string;
  startedAt: string | null;
  finishedAt: string | null;
}

export interface TriggerPersonaInput {
  event: string;
  source?: string;
  payload?: unknown;
  dedupeKey?: string;
}

export interface TriggerPersonaResult {
  triggerId: string;
  personaId: string;
  status: 'started' | 'queued' | 'deduped';
  runtime: PersonaRuntime;
}

export interface NewActionCardInput {
  refCode: string;
  title: string;
  kind?: TeamCardKind;
  summary?: string;
  tags?: string[];
  suggestedPrompt?: string;
  contextItem?: AttachedContextItem | null;
  actionType?: TeamCardActionType;
  actionLabel?: string;
  projectId?: string;
  branch?: string;
  useWorktree?: boolean | null;
  agentId?: string;
  model?: string;
  url?: string;
  chatId?: string;
}

export interface PostAsPersonaInput {
  text: string;
  actionCard?: NewActionCardInput;
  replyToTriggerId?: string;
}

export interface TeamMessage {
  id: string;
  authorKind: 'persona' | 'user';
  personaId?: string | null;
  text: string;
  timestamp: string;
  createdAt: string;
  actionCard?: TeamActionCard | null;
  toolCalls: ToolCallRecord[];
  thoughts: string[];
  route: TeamTurnRoute | null;
}

/** In-flight persona reply assembled from team_stream_* WS events. */
export interface TeamLiveStream {
  personaId: string;
  triggerId: string;
  text: string;
  toolCalls: ToolCallRecord[];
  thoughts: string[];
  route: TeamTurnRoute | null;
  startedAt: number;
}

export interface TeamChatOutcome {
  chatId: string;
  title: string;
  projectName?: string | null;
  status: TeamChatOutcomeStatus;
  summary?: string | null;
  cardId?: string | null;
  updatedAt: string;
}

export interface UpsertPersonaInput {
  name: string;
  role: string;
  initials?: string;
  accent?: string;
  avatar?: string | null;
  systemPrompt: string;
  enabled?: boolean;
  scheduleMinutes?: number;
  cronExpr?: string | null;
  eventSubscriptions?: TeamEventSubscription[];
  sources?: string[];
  runtime?: PersonaRuntime;
  agentId?: string | null;
  model?: string | null;
  routingMode?: PersonaRoutingMode;
}

export interface TeamConnectionTestResult {
  ok: boolean;
  latencyMs: number;
  message: string;
}

export interface TeamChatOutcomeInput {
  chatId: string;
  title: string;
  projectName?: string | null;
  status: TeamChatOutcomeStatus;
  summary?: string | null;
  cardId?: string | null;
}

export interface TeamRunnerState {
  runningPersonaIds: string[];
  lastTickAt: string | null;
}

export interface TeamState {
  personas: TeamPersona[];
  messages: TeamMessage[];
  chatOutcomes: TeamChatOutcome[];
  runner: TeamRunnerState;
}

export interface PersonaBuilderDraft {
  name: string;
  role: string;
  initials: string | null;
  accent: string | null;
  avatar: string | null;
  systemPrompt: string;
  runtime: PersonaRuntime;
  agentId: string | null;
  model: string | null;
  scheduleMinutes: number;
  sources: string[];
  enabled: boolean;
}

export interface PersonaBuilderMessage {
  role: 'user' | 'assistant';
  content: string;
}

export interface PersonaBuilderChatInput {
  sessionId?: string;
  messages: PersonaBuilderMessage[];
  draft?: PersonaBuilderDraft | null;
  agentId?: string;
}

export interface PersonaBuilderChatResponse {
  reply: string;
  draft: PersonaBuilderDraft | null;
  suggestions: string[];
  ready: boolean;
  createNow: boolean;
  provider: string;
}
