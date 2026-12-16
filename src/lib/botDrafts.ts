import type { PersonaBuilderDraft, TeamPersona, UpsertPersonaInput } from './teamTypes';

export const BOT_BUILDER_DRAFTS_STORAGE_KEY = 'clankers.teamBuilderDrafts.v1';
const MAX_STORED_DRAFTS = 10;

export interface BotDraftEntry {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  draft?: PersonaBuilderDraft | null;
  suggestions?: string[];
  createdPersona?: TeamPersona | null;
}

export interface BotDraftSession {
  id: string;
  sessionId: string;
  /** Short preview of the first user prompt, shown before the builder names the draft. */
  promptSummary: string;
  entries: BotDraftEntry[];
  currentDraft: PersonaBuilderDraft | null;
  createdPersona: TeamPersona | null;
  inputText: string;
  thinking: boolean;
  creating: boolean;
  errorText: string | null;
  hasUnread: boolean;
  createdAt: string;
  updatedAt: string;
}

export function newBuilderId(prefix = 'bld'): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `${prefix}-${crypto.randomUUID()}`;
  }
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

export function summarizePrompt(raw: string, maxLen = 48): string {
  const clean = raw.replace(/\s+/g, ' ').trim();
  if (!clean) return 'Draft bot';
  if (clean.length <= maxLen) return clean;
  return `${clean.slice(0, Math.max(1, maxLen - 1)).trimEnd()}…`;
}

export function createBotDraftSession(
  initialPrompt: string,
  opts?: { id?: string; sessionId?: string; now?: string }
): BotDraftSession {
  const now = opts?.now ?? new Date().toISOString();
  return {
    id: opts?.id ?? newBuilderId('draft'),
    sessionId: opts?.sessionId ?? newBuilderId('bld'),
    promptSummary: summarizePrompt(initialPrompt),
    entries: [],
    currentDraft: null,
    createdPersona: null,
    inputText: '',
    thinking: false,
    creating: false,
    errorText: null,
    hasUnread: false,
    createdAt: now,
    updatedAt: now
  };
}

export function draftDisplayName(session: BotDraftSession): string {
  const name = session.currentDraft?.name?.trim();
  return name || 'New Bot';
}

export function draftDisplaySubtitle(session: BotDraftSession): string {
  if (session.creating) return 'Creating…';
  if (session.thinking) return 'Shaping…';
  const role = session.currentDraft?.role?.trim();
  if (role) return role;
  return session.promptSummary || 'Draft';
}

export function draftToPersonaInput(draft: PersonaBuilderDraft): UpsertPersonaInput {
  return {
    name: draft.name.trim(),
    role: draft.role.trim(),
    initials: draft.initials?.trim() || undefined,
    accent: draft.accent?.trim() || undefined,
    avatar: draft.avatar ?? undefined,
    systemPrompt: draft.systemPrompt.trim(),
    enabled: draft.enabled,
    scheduleMinutes: draft.scheduleMinutes,
    sources: draft.sources,
    runtime: draft.runtime,
    agentId: draft.runtime === 'acp' ? draft.agentId : null,
    model: draft.runtime === 'llm' ? null : draft.model
  };
}

function sanitizeDraftPayload(raw: any): PersonaBuilderDraft | null {
  if (!raw || typeof raw !== 'object') return null;
  const runtime =
    raw.runtime === 'acp' || raw.runtime === 'cursor' || raw.runtime === 'llm' ? raw.runtime : 'llm';
  return {
    name: typeof raw.name === 'string' ? raw.name : '',
    role: typeof raw.role === 'string' ? raw.role : '',
    initials: typeof raw.initials === 'string' ? raw.initials : null,
    accent: typeof raw.accent === 'string' ? raw.accent : null,
    avatar: typeof raw.avatar === 'string' ? raw.avatar : null,
    systemPrompt: typeof raw.systemPrompt === 'string' ? raw.systemPrompt : '',
    runtime,
    agentId: typeof raw.agentId === 'string' ? raw.agentId : null,
    model: typeof raw.model === 'string' ? raw.model : null,
    scheduleMinutes: typeof raw.scheduleMinutes === 'number' && Number.isFinite(raw.scheduleMinutes)
      ? Math.max(0, raw.scheduleMinutes)
      : 0,
    sources: Array.isArray(raw.sources)
      ? raw.sources.filter((s: unknown): s is string => typeof s === 'string')
      : [],
    enabled: typeof raw.enabled === 'boolean' ? raw.enabled : true
  };
}

function sanitizeEntry(raw: any, index: number): BotDraftEntry | null {
  if (!raw || typeof raw !== 'object') return null;
  if (raw.role !== 'user' && raw.role !== 'assistant') return null;
  if (typeof raw.content !== 'string') return null;
  return {
    id: typeof raw.id === 'string' && raw.id ? raw.id : `restored-${index}`,
    role: raw.role,
    content: raw.content,
    draft: raw.draft ? sanitizeDraftPayload(raw.draft) : null,
    suggestions: Array.isArray(raw.suggestions)
      ? raw.suggestions.filter((s: unknown): s is string => typeof s === 'string')
      : undefined
  };
}

export function loadBotDraftSessions(key = BOT_BUILDER_DRAFTS_STORAGE_KEY): BotDraftSession[] {
  try {
    if (typeof localStorage === 'undefined') return [];
    const raw = localStorage.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const sessions: BotDraftSession[] = [];
    for (const item of parsed) {
      if (!item || typeof item !== 'object') continue;
      if (typeof item.id !== 'string' || !item.id) continue;
      const entries = Array.isArray(item.entries)
        ? item.entries
            .map((entry: unknown, i: number) => sanitizeEntry(entry, i))
            .filter((entry: BotDraftEntry | null): entry is BotDraftEntry => entry !== null)
        : [];
      if (entries.length === 0) continue;
      const firstUser = entries.find((e: BotDraftEntry) => e.role === 'user')?.content ?? '';
      const now = new Date().toISOString();
      sessions.push({
        id: item.id,
        sessionId: typeof item.sessionId === 'string' && item.sessionId ? item.sessionId : item.id,
        promptSummary:
          typeof item.promptSummary === 'string' && item.promptSummary.trim()
            ? item.promptSummary.trim()
            : summarizePrompt(firstUser),
        entries,
        currentDraft: sanitizeDraftPayload(item.currentDraft),
        createdPersona: null,
        inputText: typeof item.inputText === 'string' ? item.inputText : '',
        thinking: false,
        creating: false,
        errorText: typeof item.errorText === 'string' ? item.errorText : null,
        hasUnread: false,
        createdAt: typeof item.createdAt === 'string' ? item.createdAt : now,
        updatedAt: typeof item.updatedAt === 'string' ? item.updatedAt : now
      });
      if (sessions.length >= MAX_STORED_DRAFTS) break;
    }
    return sessions;
  } catch {
    return [];
  }
}

export function saveBotDraftSessions(
  sessions: BotDraftSession[],
  key = BOT_BUILDER_DRAFTS_STORAGE_KEY
): void {
  try {
    if (typeof localStorage === 'undefined') return;
    const persistable = sessions
      .filter((s) => !s.createdPersona && s.entries.length > 0)
      .slice(0, MAX_STORED_DRAFTS)
      .map((s) => ({
        id: s.id,
        sessionId: s.sessionId,
        promptSummary: s.promptSummary,
        entries: s.entries
          .filter((e) => !e.createdPersona)
          .map((e) => ({
            id: e.id,
            role: e.role,
            content: e.content,
            draft: e.draft ?? null,
            suggestions: e.suggestions
          })),
        currentDraft: s.currentDraft,
        inputText: s.inputText,
        errorText: s.errorText,
        createdAt: s.createdAt,
        updatedAt: s.updatedAt
      }));
    if (persistable.length === 0) {
      localStorage.removeItem(key);
    } else {
      localStorage.setItem(key, JSON.stringify(persistable));
    }
  } catch {
    // ignore storage errors
  }
}
