import { getApiBase, getAuthToken } from './api';
import type {
  TeamActionCard,
  TeamBrainConfig,
  TeamCardKind,
  TeamCardStatus,
  TeamChatOutcome,
  TeamChatOutcomeInput,
  TeamConnectionTestResult,
  TeamMessage,
  TeamPersona,
  TeamState,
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

export function mapPersona(raw: any): TeamPersona {
  return {
    id: String(raw.id),
    name: raw.name ?? '',
    role: raw.role ?? '',
    initials: raw.initials ?? String(raw.name ?? '?').slice(0, 2).toUpperCase(),
    accent: raw.accent ?? '#5e6ad2',
    status: raw.status === 'running' || raw.status === 'idle' ? raw.status : 'online',
    systemPrompt: raw.system_prompt ?? '',
    enabled: raw.enabled ?? true,
    scheduleMinutes: Number(raw.schedule_minutes ?? 0),
    sources: strArray(raw.sources),
    lastRunAt: raw.last_run_at ?? null,
    isBuiltin: Boolean(raw.is_builtin)
  };
}

export function mapCard(raw: any): TeamActionCard {
  const kind: TeamCardKind =
    raw.kind === 'pr' || raw.kind === 'qa' || raw.kind === 'chat' ? raw.kind : 'linear';
  const status: TeamCardStatus =
    raw.status === 'started' || raw.status === 'dismissed' ? raw.status : 'pending';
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
    createdAt: raw.created_at ?? '',
    updatedAt: raw.updated_at ?? raw.created_at ?? ''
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
    actionCard: raw.action_card ? mapCard(raw.action_card) : null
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
  if (input.systemPrompt !== undefined) body.system_prompt = input.systemPrompt;
  if (input.enabled !== undefined) body.enabled = input.enabled;
  if (input.scheduleMinutes !== undefined) body.schedule_minutes = input.scheduleMinutes;
  if (input.sources !== undefined) body.sources = input.sources;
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

export async function apiResetTeam(target: TeamApiTarget): Promise<TeamState> {
  return mapState(await teamReq<any>(target, '/api/team/reset', { method: 'POST' }));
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
