import { getApiBase, getAuthToken } from './api';
import type { ToolCallRecord } from './types';
import { TEAM_EVENT_SUBSCRIPTIONS } from './teamTypes';
import type {
  NewActionCardInput,
  PersonaBuilderChatInput,
  PersonaBuilderChatResponse,
  PersonaBuilderDraft,
  PersonaRoutingMode,
  PersonaRuntime,
  PostAsPersonaInput,
  TeamActionCard,
  TeamBrainConfig,
  TeamCardActionType,
  TeamCardKind,
  TeamCardStatus,
  TeamChatOutcome,
  TeamEventSubscription,
  TeamChatOutcomeInput,
  TeamConnectionTestResult,
  TeamMessage,
  TeamPersona,
  TeamTurnRoute,
  TeamState,
  TeamTrigger,
  TeamTriggerStatus,
  TriggerPersonaInput,
  TriggerPersonaResult,
  UpsertPersonaInput
} from './teamTypes';

export interface TeamApiTarget {
  baseUrl: string;
  token: string;
}

export const DEFAULT_TEAM_BRAIN_CONFIG: TeamBrainConfig = {
  mode: 'local',
  remoteUrl: '',
  authToken: ''
};

export function normalizeRemoteUrl(raw: string): string {
  let url = raw.trim().replace(/\/+$/, '');
  if (url && !/^[a-z][a-z0-9+.-]*:\/\//i.test(url)) url = `http://${url}`;
  return url;
}

/** Validates a user-supplied remote URL; returns a clean origin + pathname (no creds/query/hash). */
export function parseRemoteBaseUrl(raw: string): string {
  const normalized = normalizeRemoteUrl(raw);
  if (!normalized) throw new Error('Remote Team Brain URL is not configured');
  let url: URL;
  try {
    url = new URL(normalized);
  } catch {
    throw new Error(`Invalid Remote Team Brain URL: ${raw.trim()}`);
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    throw new Error('Remote Team Brain URL must start with http:// or https://');
  }
  if (url.username || url.password) {
    throw new Error('Remote Team Brain URL must not contain credentials; use the token field');
  }
  return `${url.origin}${url.pathname.replace(/\/+$/, '')}`;
}

export function resolveTeamTarget(config: TeamBrainConfig): TeamApiTarget {
  if (config.mode === 'remote') {
    return { baseUrl: parseRemoteBaseUrl(config.remoteUrl), token: config.authToken.trim() };
  }
  return { baseUrl: getApiBase(), token: getAuthToken() };
}

export function getTeamWsUrl(target: TeamApiTarget): string {
  const wsBase = target.baseUrl.replace(/^http:\/\//i, 'ws://').replace(/^https:\/\//i, 'wss://');
  const url = `${wsBase}/api/ws`;
  return target.token ? `${url}?token=${encodeURIComponent(target.token)}` : url;
}

async function teamReq<T>(target: TeamApiTarget, path: string, init?: RequestInit): Promise<T> {
  const headers: Record<string, string> = {};
  if (init?.body !== undefined && init?.body !== null) headers['Content-Type'] = 'application/json';
  if (target.token) headers['Authorization'] = `Bearer ${target.token}`;
  const res = await fetch(`${target.baseUrl}${path}`, {
    ...init,
    headers: { ...headers, ...(init?.headers as Record<string, string> | undefined) }
  });
  if (!res.ok) {
    let msg = `${res.status} ${res.statusText}`;
    try {
      const body = await res.json();
      if (body?.error) msg = String(body.error);
    } catch {
      // non-JSON error body
    }
    throw new Error(msg);
  }
  return res.json() as Promise<T>;
}

// --- Mapping (snake_case wire -> camelCase) -----------------------------------

export function formatTeamTimestamp(iso: string | null | undefined): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}

function strArray(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
}

function optStr(v: unknown): string | null {
  return typeof v === 'string' && v.length > 0 ? v : null;
}

function mapEventSubscriptions(v: unknown): TeamEventSubscription[] {
  return TEAM_EVENT_SUBSCRIPTIONS.filter((ev) => Array.isArray(v) && v.includes(ev));
}

export function mapToolCall(raw: any): ToolCallRecord {
  return {
    id: String(raw?.id ?? ''),
    title: typeof raw?.title === 'string' ? raw.title : '',
    kind: typeof raw?.kind === 'string' ? raw.kind : '',
    status: typeof raw?.status === 'string' ? raw.status : '',
    input: raw?.input,
    output: raw?.output,
    diff: typeof raw?.diff === 'string' ? raw.diff : null
  };
}

function mapToolCalls(v: unknown): ToolCallRecord[] {
  return Array.isArray(v) ? v.filter((x) => x && typeof x === 'object').map(mapToolCall) : [];
}

function mapRuntime(v: unknown): PersonaRuntime {
  return v === 'acp' || v === 'cursor' ? v : 'llm';
}

function mapRoutingMode(v: unknown): PersonaRoutingMode {
  return v === 'pinned' ? 'pinned' : 'auto';
}

export function mapTurnRoute(raw: any): TeamTurnRoute | null {
  if (!raw || typeof raw !== 'object' || typeof raw.intent !== 'string') return null;
  return {
    intent: raw.intent,
    agentId: optStr(raw.agent_id),
    model: optStr(raw.model),
    reason: typeof raw.reason === 'string' ? raw.reason : '',
    source: typeof raw.source === 'string' ? raw.source : ''
  };
}

function mapActionType(v: unknown): TeamCardActionType {
  return v === 'open_chat' || v === 'open_url' || v === 'confirm' ? v : 'start_chat';
}

export function mapPersona(raw: any): TeamPersona {
  return {
    id: String(raw.id),
    name: raw.name ?? '',
    role: raw.role ?? '',
    initials: raw.initials ?? String(raw.name ?? '?').slice(0, 2).toUpperCase(),
    accent: raw.accent ?? '#5e6ad2',
    avatar: optStr(raw.avatar),
    status: raw.status === 'running' || raw.status === 'idle' ? raw.status : 'online',
    systemPrompt: raw.system_prompt ?? '',
    enabled: raw.enabled ?? true,
    scheduleMinutes: Number(raw.schedule_minutes ?? 0),
    cronExpr: optStr(typeof raw.cron_expr === 'string' ? raw.cron_expr.trim() : null),
    eventSubscriptions: mapEventSubscriptions(raw.event_subscriptions),
    sources: strArray(raw.sources),
    lastRunAt: raw.last_run_at ?? null,
    isBuiltin: Boolean(raw.is_builtin),
    runtime: mapRuntime(raw.runtime),
    agentId: optStr(raw.agent_id),
    model: optStr(raw.model),
    routingMode: mapRoutingMode(raw.routing_mode),
    workspaceDir: typeof raw.workspace_dir === 'string' ? raw.workspace_dir : '',
    lastError: optStr(raw.last_error)
  };
}

export function mapCard(raw: any): TeamActionCard {
  const kind: TeamCardKind =
    raw.kind === 'pr' || raw.kind === 'qa' || raw.kind === 'chat' ? raw.kind : 'linear';
  const status: TeamCardStatus =
    raw.status === 'started' || raw.status === 'dismissed' || raw.status === 'approved'
      ? raw.status
      : 'pending';
  return {
    id: String(raw.id),
    messageId: raw.message_id ?? '',
    kind,
    refCode: raw.ref_code ?? '',
    title: raw.title ?? '',
    summary: raw.summary ?? '',
    tags: strArray(raw.tags),
    suggestedPrompt: raw.suggested_prompt ?? '',
    contextItem: raw.context_item ?? null,
    status,
    startedChatId: raw.started_chat_id ?? null,
    actionType: mapActionType(raw.action_type),
    actionLabel: optStr(raw.action_label),
    projectId: optStr(raw.project_id),
    branch: optStr(raw.branch),
    useWorktree: typeof raw.use_worktree === 'boolean' ? raw.use_worktree : null,
    agentId: optStr(raw.agent_id),
    model: optStr(raw.model),
    url: optStr(raw.url),
    chatId: optStr(raw.chat_id),
    createdAt: raw.created_at ?? '',
    updatedAt: raw.updated_at ?? raw.created_at ?? ''
  };
}

function mapTriggerStatus(v: unknown): TeamTriggerStatus {
  return v === 'running' || v === 'done' || v === 'failed' ? v : 'queued';
}

export function mapTrigger(raw: any): TeamTrigger {
  return {
    id: String(raw.id),
    personaId: String(raw.persona_id ?? ''),
    source: raw.source ?? 'manual',
    event: raw.event ?? '',
    payload: raw.payload ?? null,
    dedupeKey: optStr(raw.dedupe_key),
    status: mapTriggerStatus(raw.status),
    error: optStr(raw.error),
    messageId: optStr(raw.message_id),
    createdAt: raw.created_at ?? '',
    startedAt: raw.started_at ?? null,
    finishedAt: raw.finished_at ?? null
  };
}

export function mapMessage(raw: any): TeamMessage {
  const createdAt: string = raw.created_at ?? '';
  return {
    id: String(raw.id),
    authorKind: raw.author_kind === 'user' ? 'user' : 'persona',
    personaId: raw.persona_id ?? null,
    text: raw.text ?? '',
    timestamp: formatTeamTimestamp(createdAt),
    createdAt,
    actionCard: raw.action_card ? mapCard(raw.action_card) : null,
    toolCalls: mapToolCalls(raw.tool_calls),
    thoughts: strArray(raw.thoughts),
    route: mapTurnRoute(raw.route)
  };
}

export function mapChatOutcome(raw: any): TeamChatOutcome {
  const status = raw.status;
  return {
    chatId: String(raw.chat_id),
    title: raw.title ?? '',
    projectName: raw.project_name ?? null,
    status:
      status === 'active' || status === 'completed' || status === 'blocked' ? status : 'started',
    summary: raw.summary ?? null,
    cardId: raw.card_id ?? null,
    updatedAt: raw.updated_at ?? ''
  };
}

export function mapState(raw: any): TeamState {
  return {
    personas: (raw?.personas ?? []).map(mapPersona),
    messages: (raw?.messages ?? []).map(mapMessage),
    chatOutcomes: (raw?.chat_outcomes ?? []).map(mapChatOutcome),
    runner: {
      runningPersonaIds: strArray(raw?.runner?.running_persona_ids),
      lastTickAt: raw?.runner?.last_tick_at ?? null
    }
  };
}

function personaBody(input: Partial<UpsertPersonaInput>): Record<string, unknown> {
  const body: Record<string, unknown> = {};
  if (input.name !== undefined) body.name = input.name;
  if (input.role !== undefined) body.role = input.role;
  if (input.initials !== undefined) body.initials = input.initials;
  if (input.accent !== undefined) body.accent = input.accent;
  if (input.avatar !== undefined) body.avatar = input.avatar;
  if (input.systemPrompt !== undefined) body.system_prompt = input.systemPrompt;
  if (input.enabled !== undefined) body.enabled = input.enabled;
  if (input.scheduleMinutes !== undefined) body.schedule_minutes = input.scheduleMinutes;
  if (input.cronExpr !== undefined) body.cron_expr = input.cronExpr;
  if (input.eventSubscriptions !== undefined) body.event_subscriptions = input.eventSubscriptions;
  if (input.sources !== undefined) body.sources = input.sources;
  if (input.runtime !== undefined) body.runtime = input.runtime;
  if (input.agentId !== undefined) body.agent_id = input.agentId;
  if (input.model !== undefined) body.model = input.model;
  if (input.routingMode !== undefined) body.routing_mode = input.routingMode;
  return body;
}

function actionCardBody(card: NewActionCardInput): Record<string, unknown> {
  const body: Record<string, unknown> = { ref_code: card.refCode, title: card.title };
  if (card.kind !== undefined) body.kind = card.kind;
  if (card.summary !== undefined) body.summary = card.summary;
  if (card.tags !== undefined) body.tags = card.tags;
  if (card.suggestedPrompt !== undefined) body.suggested_prompt = card.suggestedPrompt;
  if (card.contextItem) body.context_item = card.contextItem;
  if (card.actionType !== undefined) body.action_type = card.actionType;
  if (card.actionLabel !== undefined) body.action_label = card.actionLabel;
  if (card.projectId !== undefined) body.project_id = card.projectId;
  if (card.branch !== undefined) body.branch = card.branch;
  if (card.useWorktree !== undefined) body.use_worktree = card.useWorktree;
  if (card.agentId !== undefined) body.agent_id = card.agentId;
  if (card.model !== undefined) body.model = card.model;
  if (card.url !== undefined) body.url = card.url;
  if (card.chatId !== undefined) body.chat_id = card.chatId;
  return body;
}

const enc = encodeURIComponent;
const json = (body: unknown): RequestInit => ({ method: 'POST', body: JSON.stringify(body) });

// --- Endpoints ----------------------------------------------------------------

export async function fetchTeamState(target: TeamApiTarget): Promise<TeamState> {
  return mapState(await teamReq<any>(target, '/api/team/state'));
}

export async function apiCreatePersona(
  target: TeamApiTarget,
  input: UpsertPersonaInput
): Promise<TeamPersona> {
  return mapPersona(await teamReq<any>(target, '/api/team/personas', json(personaBody(input))));
}

export async function apiUpdatePersona(
  target: TeamApiTarget,
  id: string,
  patch: Partial<UpsertPersonaInput>
): Promise<TeamPersona> {
  return mapPersona(
    await teamReq<any>(target, `/api/team/personas/${enc(id)}`, {
      method: 'PATCH',
      body: JSON.stringify(personaBody(patch))
    })
  );
}

export async function apiDeletePersona(target: TeamApiTarget, id: string): Promise<void> {
  await teamReq<{ deleted: boolean }>(target, `/api/team/personas/${enc(id)}`, {
    method: 'DELETE'
  });
}

export async function apiPostTeamMessage(
  target: TeamApiTarget,
  text: string,
  personaId?: string
): Promise<{ userMessage: TeamMessage; replyPending: boolean }> {
  const res = await teamReq<any>(
    target,
    '/api/team/messages',
    json(personaId ? { text, persona_id: personaId } : { text })
  );
  return { userMessage: mapMessage(res.user_message), replyPending: Boolean(res.reply_pending) };
}

export async function apiSetCardStatus(
  target: TeamApiTarget,
  cardId: string,
  status: TeamCardStatus,
  startedChatId?: string | null
): Promise<TeamActionCard> {
  const body: Record<string, unknown> = { status };
  if (startedChatId !== undefined) body.started_chat_id = startedChatId;
  return mapCard(await teamReq<any>(target, `/api/team/cards/${enc(cardId)}/status`, json(body)));
}

export async function apiRunPersona(
  target: TeamApiTarget,
  personaId: string
): Promise<{ started: boolean; personaId: string }> {
  const res = await teamReq<any>(target, `/api/team/personas/${enc(personaId)}/run`, {
    method: 'POST'
  });
  return { started: Boolean(res?.started), personaId: String(res?.persona_id ?? personaId) };
}

export async function apiRunAll(
  target: TeamApiTarget
): Promise<{ started: boolean; personaIds: string[] }> {
  const res = await teamReq<any>(target, '/api/team/run', { method: 'POST' });
  return { started: Boolean(res?.started), personaIds: strArray(res?.persona_ids) };
}

export async function triggerPersona(
  target: TeamApiTarget,
  personaId: string,
  input: TriggerPersonaInput
): Promise<TriggerPersonaResult> {
  const body: Record<string, unknown> = { event: input.event };
  if (input.source !== undefined) body.source = input.source;
  if (input.payload !== undefined) body.payload = input.payload;
  if (input.dedupeKey !== undefined) body.dedupe_key = input.dedupeKey;
  const res = await teamReq<any>(target, `/api/team/personas/${enc(personaId)}/trigger`, json(body));
  const status = res?.status;
  return {
    triggerId: String(res?.trigger_id ?? ''),
    personaId: String(res?.persona_id ?? personaId),
    status: status === 'queued' || status === 'deduped' ? status : 'started',
    runtime: mapRuntime(res?.runtime)
  };
}

export async function listTriggers(
  target: TeamApiTarget,
  personaId: string,
  limit = 20
): Promise<TeamTrigger[]> {
  const res = await teamReq<any>(
    target,
    `/api/team/personas/${enc(personaId)}/triggers?limit=${limit}`
  );
  return Array.isArray(res) ? res.map(mapTrigger) : [];
}

export async function stopPersona(
  target: TeamApiTarget,
  personaId: string
): Promise<{ stopped: boolean }> {
  const res = await teamReq<any>(target, `/api/team/personas/${enc(personaId)}/stop`, {
    method: 'POST'
  });
  return { stopped: Boolean(res?.stopped) };
}

export async function postAsPersona(
  target: TeamApiTarget,
  personaId: string,
  input: PostAsPersonaInput
): Promise<TeamMessage> {
  const body: Record<string, unknown> = { text: input.text };
  if (input.actionCard) body.action_card = actionCardBody(input.actionCard);
  if (input.replyToTriggerId) body.reply_to_trigger_id = input.replyToTriggerId;
  return mapMessage(
    await teamReq<any>(target, `/api/team/personas/${enc(personaId)}/post`, json(body))
  );
}

export async function apiPostChatOutcome(
  target: TeamApiTarget,
  input: TeamChatOutcomeInput
): Promise<TeamChatOutcome> {
  const body: Record<string, unknown> = {
    chat_id: input.chatId,
    title: input.title,
    status: input.status
  };
  if (input.projectName) body.project_name = input.projectName;
  if (input.summary) body.summary = input.summary;
  if (input.cardId) body.card_id = input.cardId;
  return mapChatOutcome(await teamReq<any>(target, '/api/team/chat-outcomes', json(body)));
}

export function mapBuilderDraft(raw: any): PersonaBuilderDraft {
  return {
    name: typeof raw?.name === 'string' ? raw.name : '',
    role: typeof raw?.role === 'string' ? raw.role : '',
    initials: optStr(raw?.initials),
    accent: optStr(raw?.accent),
    avatar: optStr(raw?.avatar),
    systemPrompt: typeof raw?.system_prompt === 'string' ? raw.system_prompt : '',
    runtime: mapRuntime(raw?.runtime),
    agentId: optStr(raw?.agent_id),
    model: optStr(raw?.model),
    scheduleMinutes: Number(raw?.schedule_minutes ?? 0),
    sources: strArray(raw?.sources),
    enabled: raw?.enabled ?? true
  };
}

function builderDraftBody(draft: PersonaBuilderDraft): Record<string, unknown> {
  return {
    name: draft.name,
    role: draft.role,
    initials: draft.initials,
    accent: draft.accent,
    avatar: draft.avatar,
    system_prompt: draft.systemPrompt,
    runtime: draft.runtime,
    agent_id: draft.agentId,
    model: draft.model,
    schedule_minutes: draft.scheduleMinutes,
    sources: draft.sources,
    enabled: draft.enabled
  };
}

export async function apiPersonaBuilderChat(
  target: TeamApiTarget,
  input: PersonaBuilderChatInput,
  signal?: AbortSignal
): Promise<PersonaBuilderChatResponse> {
  const body: Record<string, unknown> = {
    messages: input.messages.map((m) => ({ role: m.role, content: m.content }))
  };
  if (input.sessionId) body.session_id = input.sessionId;
  if (input.draft) body.draft = builderDraftBody(input.draft);
  if (input.agentId) body.agent_id = input.agentId;

  const res = await teamReq<any>(target, '/api/team/persona-builder/chat', {
    method: 'POST',
    body: JSON.stringify(body),
    signal
  });
  return {
    reply: typeof res?.reply === 'string' ? res.reply : '',
    draft: res?.draft ? mapBuilderDraft(res.draft) : null,
    suggestions: strArray(res?.suggestions),
    ready: Boolean(res?.ready),
    createNow: Boolean(res?.create_now),
    provider: typeof res?.provider === 'string' ? res.provider : 'fallback'
  };
}

export async function apiResetTeam(target: TeamApiTarget): Promise<TeamState> {
  return mapState(await teamReq<any>(target, '/api/team/reset', { method: 'POST' }));
}

export async function apiScanLinearForTeam(
  target: TeamApiTarget
): Promise<{ ok: boolean; dispatched: number }> {
  const res = await teamReq<any>(target, '/api/team/linear/scan', { method: 'POST' });
  return {
    ok: Boolean(res?.ok),
    dispatched: typeof res?.dispatched === 'number' ? res.dispatched : 0
  };
}

export async function apiTestConnection(
  config: TeamBrainConfig
): Promise<TeamConnectionTestResult> {
  const started = performance.now();
  try {
    const target = resolveTeamTarget(config);
    // /api/health skips auth; the team state route also validates token, CORS and Team routes.
    await teamReq<unknown>(target, '/api/health');
    await teamReq<unknown>(target, '/api/team/state');
    const latencyMs = Math.round(performance.now() - started);
    return { ok: true, latencyMs, message: `Connected (${latencyMs} ms)` };
  } catch (e: any) {
    return {
      ok: false,
      latencyMs: Math.round(performance.now() - started),
      message: e?.message || 'Connection failed'
    };
  }
}
