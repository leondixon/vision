import {
  ACTIVE_CHAT_STORAGE_KEY,
  loadActiveChatId,
  saveActiveChatId
} from './chatStreams';
import type {
  ApprovalRequestRecord,
  Chat,
  PermissionRequestEvent,
  Project,
  RunningChatEntry,
  TranscriptDetailMode
} from './types';

export const UI_STATE_STORAGE_KEY = 'clankers.uiState';
export const COMPOSER_DRAFTS_STORAGE_KEY = 'clankers.composerDrafts';
export const CHAT_DRAWER_STATES_STORAGE_KEY = 'clankers.chatDrawerStates';
export const NEW_CHAT_DRAFT_KEY = '__new__';
export const TRANSCRIPT_DETAIL_MODE_STORAGE_KEY = 'clankers.transcriptDetailMode';

const MAX_STORED_DRAFTS = 50;
const MAX_STORED_DRAWER_STATES = 100;

export type ContextDrawerTab =
  | 'home'
  | 'work'
  | 'linear'
  | 'slack'
  | 'diff'
  | 'swarm'
  | 'sidechat'
  | 'docs'
  | 'terminal'
  | 'browser';
export type SettingsTab = 'general' | 'shortcuts' | 'approvals' | 'agents' | 'mcp' | 'providers' | 'integrations' | 'brain';
export type WorkspaceView = 'chat' | 'team';
export type SidebarTab = 'chats' | 'inbox' | 'team';

export interface ChatDrawerState {
  open: boolean;
  tab: ContextDrawerTab;
  activeDocPath?: string | null;
}

export const DEFAULT_CHAT_DRAWER_STATE: ChatDrawerState = {
  open: false,
  tab: 'home'
};

export interface PersistedUiState {
  activeChatId: string | null;
  contextDrawerOpen: boolean;
  contextDrawerTab: ContextDrawerTab;
  settingsOpen: boolean;
  settingsTab: SettingsTab;
  workspaceView: WorkspaceView;
  sidebarTab: SidebarTab;
}

export const DEFAULT_UI_STATE: PersistedUiState = {
  activeChatId: null,
  contextDrawerOpen: false,
  contextDrawerTab: 'home',
  settingsOpen: false,
  settingsTab: 'general',
  workspaceView: 'chat',
  sidebarTab: 'chats'
};

// A persisted 'team' drawer tab predates Team moving to the main workspace; it falls back to 'home'.
function isContextDrawerTab(value: unknown): value is ContextDrawerTab {
  return (
    value === 'home' ||
    value === 'work' ||
    value === 'linear' ||
    value === 'slack' ||
    value === 'diff' ||
    value === 'swarm' ||
    value === 'sidechat' ||
    value === 'docs' ||
    value === 'terminal' ||
    value === 'browser'
  );
}

function isSettingsTab(value: unknown): value is SettingsTab {
  return (
    value === 'general' ||
    value === 'shortcuts' ||
    value === 'approvals' ||
    value === 'agents' ||
    value === 'mcp' ||
    value === 'providers' ||
    value === 'integrations' ||
    value === 'brain'
  );
}

function isWorkspaceView(value: unknown): value is WorkspaceView {
  return value === 'chat' || value === 'team';
}

function isSidebarTab(value: unknown): value is SidebarTab {
  return value === 'chats' || value === 'inbox' || value === 'team';
}

function normalizeChatId(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function getInitialThreadIdFromLocation(): string | null {
  try {
    if (typeof window === 'undefined' || !window.location?.search) return null;
    const raw = new URLSearchParams(window.location.search).get('threadId');
    return normalizeChatId(raw);
  } catch {
    return null;
  }
}

export function sanitizeUiState(
  raw: unknown,
  fallbackActiveChatId: string | null = null
): PersistedUiState {
  if (!raw || typeof raw !== 'object') {
    return { ...DEFAULT_UI_STATE, activeChatId: fallbackActiveChatId };
  }
  const obj = raw as Record<string, unknown>;
  const activeChatId = 'activeChatId' in obj ? normalizeChatId(obj.activeChatId) : fallbackActiveChatId;

  return {
    activeChatId,
    contextDrawerOpen: Boolean(obj.contextDrawerOpen),
    contextDrawerTab: isContextDrawerTab(obj.contextDrawerTab)
      ? obj.contextDrawerTab
      : DEFAULT_UI_STATE.contextDrawerTab,
    // Never restore Settings modal open across reloads.
    settingsOpen: false,
    settingsTab: isSettingsTab(obj.settingsTab) ? obj.settingsTab : DEFAULT_UI_STATE.settingsTab,
    workspaceView: isWorkspaceView(obj.workspaceView)
      ? obj.workspaceView
      : DEFAULT_UI_STATE.workspaceView,
    sidebarTab: isSidebarTab(obj.sidebarTab) ? obj.sidebarTab : DEFAULT_UI_STATE.sidebarTab
  };
}

export function loadUiState(
  storageKey = UI_STATE_STORAGE_KEY,
  legacyActiveChatKey = ACTIVE_CHAT_STORAGE_KEY
): PersistedUiState {
  const legacyActiveChatId = loadActiveChatId(legacyActiveChatKey);
  try {
    if (typeof localStorage === 'undefined') {
      return { ...DEFAULT_UI_STATE, activeChatId: legacyActiveChatId };
    }
    const raw = localStorage.getItem(storageKey);
    if (!raw) {
      return { ...DEFAULT_UI_STATE, activeChatId: legacyActiveChatId };
    }
    const parsed = JSON.parse(raw);
    return sanitizeUiState(parsed, legacyActiveChatId);
  } catch {
    return { ...DEFAULT_UI_STATE, activeChatId: legacyActiveChatId };
  }
}

export function saveUiState(
  state: PersistedUiState,
  storageKey = UI_STATE_STORAGE_KEY,
  legacyActiveChatKey = ACTIVE_CHAT_STORAGE_KEY
): void {
  const normalized: PersistedUiState = {
    activeChatId: normalizeChatId(state.activeChatId),
    contextDrawerOpen: Boolean(state.contextDrawerOpen),
    contextDrawerTab: isContextDrawerTab(state.contextDrawerTab)
      ? state.contextDrawerTab
      : DEFAULT_UI_STATE.contextDrawerTab,
    // Do not persist settingsOpen across reloads.
    settingsOpen: false,
    settingsTab: isSettingsTab(state.settingsTab)
      ? state.settingsTab
      : DEFAULT_UI_STATE.settingsTab,
    workspaceView: isWorkspaceView(state.workspaceView)
      ? state.workspaceView
      : DEFAULT_UI_STATE.workspaceView,
    sidebarTab: isSidebarTab(state.sidebarTab) ? state.sidebarTab : DEFAULT_UI_STATE.sidebarTab
  };
  saveActiveChatId(normalized.activeChatId, legacyActiveChatKey);
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(storageKey, JSON.stringify(normalized));
  } catch {
    // ignore storage errors
  }
}

export function getComposerDraftKey(chatId: string | null | undefined): string {
  return normalizeChatId(chatId) ?? NEW_CHAT_DRAFT_KEY;
}

function loadDraftMap(storageKey: string): Record<string, string> {
  try {
    if (typeof localStorage === 'undefined') return {};
    const raw = localStorage.getItem(storageKey);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return {};
    const result: Record<string, string> = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      if (typeof value === 'string' && value.length > 0) {
        result[key] = value;
      }
    }
    return result;
  } catch {
    return {};
  }
}

function saveDraftMap(map: Record<string, string>, storageKey: string): void {
  try {
    if (typeof localStorage === 'undefined') return;
    const entries = Object.entries(map);
    if (entries.length === 0) {
      localStorage.removeItem(storageKey);
      return;
    }
    const trimmed =
      entries.length > MAX_STORED_DRAFTS
        ? Object.fromEntries(entries.slice(entries.length - MAX_STORED_DRAFTS))
        : map;
    localStorage.setItem(storageKey, JSON.stringify(trimmed));
  } catch {
    // ignore storage errors
  }
}

export function loadComposerDraft(
  chatId: string | null | undefined,
  storageKey = COMPOSER_DRAFTS_STORAGE_KEY
): string {
  const key = getComposerDraftKey(chatId);
  const map = loadDraftMap(storageKey);
  return map[key] ?? '';
}

export function saveComposerDraft(
  chatId: string | null | undefined,
  draft: string,
  storageKey = COMPOSER_DRAFTS_STORAGE_KEY
): void {
  const key = getComposerDraftKey(chatId);
  const map = loadDraftMap(storageKey);
  if (draft.length === 0) {
    if (!(key in map)) return;
    delete map[key];
  } else {
    // Re-insert so the most recently edited drafts stay at the end when trimming.
    delete map[key];
    map[key] = draft;
  }
  saveDraftMap(map, storageKey);
}

export function clearComposerDraft(
  chatId: string | null | undefined,
  storageKey = COMPOSER_DRAFTS_STORAGE_KEY
): void {
  saveComposerDraft(chatId, '', storageKey);
}

function normalizeDocPath(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function normalizeDrawerState(value: unknown): ChatDrawerState | null {
  if (!value || typeof value !== 'object') return null;
  const obj = value as Record<string, unknown>;
  const activeDocPath = normalizeDocPath(obj.activeDocPath);
  const normalized: ChatDrawerState = {
    open: Boolean(obj.open),
    tab: isContextDrawerTab(obj.tab) ? obj.tab : DEFAULT_CHAT_DRAWER_STATE.tab
  };
  if (activeDocPath) {
    normalized.activeDocPath = activeDocPath;
  }
  return normalized;
}

function loadChatDrawerStateMap(storageKey: string): Record<string, ChatDrawerState> {
  try {
    if (typeof localStorage === 'undefined') return {};
    const raw = localStorage.getItem(storageKey);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') return {};
    const result: Record<string, ChatDrawerState> = {};
    for (const [key, value] of Object.entries(parsed as Record<string, unknown>)) {
      const normalized = normalizeDrawerState(value);
      if (normalized) result[key] = normalized;
    }
    return result;
  } catch {
    return {};
  }
}

function saveChatDrawerStateMap(map: Record<string, ChatDrawerState>, storageKey: string): void {
  try {
    if (typeof localStorage === 'undefined') return;
    const entries = Object.entries(map);
    if (entries.length === 0) {
      localStorage.removeItem(storageKey);
      return;
    }
    const trimmed =
      entries.length > MAX_STORED_DRAWER_STATES
        ? Object.fromEntries(entries.slice(entries.length - MAX_STORED_DRAWER_STATES))
        : map;
    localStorage.setItem(storageKey, JSON.stringify(trimmed));
  } catch {
    // ignore storage errors
  }
}

export function loadChatDrawerState(
  chatId: string | null | undefined,
  fallback: ChatDrawerState = DEFAULT_CHAT_DRAWER_STATE,
  storageKey = CHAT_DRAWER_STATES_STORAGE_KEY
): ChatDrawerState {
  const key = getComposerDraftKey(chatId);
  const map = loadChatDrawerStateMap(storageKey);
  return map[key] ? { ...map[key] } : { ...fallback };
}

export function saveChatDrawerState(
  chatId: string | null | undefined,
  state: ChatDrawerState,
  storageKey = CHAT_DRAWER_STATES_STORAGE_KEY
): void {
  const key = getComposerDraftKey(chatId);
  const activeDocPath = normalizeDocPath(state.activeDocPath);
  const normalized: ChatDrawerState = {
    open: Boolean(state.open),
    tab: isContextDrawerTab(state.tab) ? state.tab : DEFAULT_CHAT_DRAWER_STATE.tab
  };
  if (activeDocPath) {
    normalized.activeDocPath = activeDocPath;
  }
  const map = loadChatDrawerStateMap(storageKey);
  if (!normalized.open && normalized.tab === DEFAULT_CHAT_DRAWER_STATE.tab && !activeDocPath) {
    if (!(key in map)) return;
    delete map[key];
  } else {
    delete map[key];
    map[key] = normalized;
  }
  saveChatDrawerStateMap(map, storageKey);
}

export function clearChatDrawerState(
  chatId: string | null | undefined,
  storageKey = CHAT_DRAWER_STATES_STORAGE_KEY
): void {
  saveChatDrawerState(chatId, DEFAULT_CHAT_DRAWER_STATE, storageKey);
}

export function moveChatDrawerState(
  fromChatId: string | null | undefined,
  toChatId: string | null | undefined,
  storageKey = CHAT_DRAWER_STATES_STORAGE_KEY
): void {
  const fromKey = getComposerDraftKey(fromChatId);
  const toKey = getComposerDraftKey(toChatId);
  if (fromKey === toKey) return;
  const map = loadChatDrawerStateMap(storageKey);
  const existing = map[fromKey];
  if (existing) {
    delete map[fromKey];
    delete map[toKey];
    map[toKey] = existing;
    saveChatDrawerStateMap(map, storageKey);
  }
}

export const TRANSCRIPT_DETAIL_MODES: readonly TranscriptDetailMode[] = [
  'normal',
  'thinking',
  'verbose'
];
export const DEFAULT_TRANSCRIPT_DETAIL_MODE: TranscriptDetailMode = 'normal';

export function isTranscriptDetailMode(value: unknown): value is TranscriptDetailMode {
  return value === 'normal' || value === 'thinking' || value === 'verbose';
}

export function nextTranscriptDetailMode(mode: TranscriptDetailMode): TranscriptDetailMode {
  const idx = TRANSCRIPT_DETAIL_MODES.indexOf(mode);
  return TRANSCRIPT_DETAIL_MODES[(idx + 1) % TRANSCRIPT_DETAIL_MODES.length];
}

// Kept in its own key (not PersistedUiState) so existing persisted ui-state shapes stay valid.
export function loadTranscriptDetailMode(
  storageKey = TRANSCRIPT_DETAIL_MODE_STORAGE_KEY
): TranscriptDetailMode {
  try {
    if (typeof localStorage === 'undefined') return DEFAULT_TRANSCRIPT_DETAIL_MODE;
    const raw = localStorage.getItem(storageKey);
    return isTranscriptDetailMode(raw) ? raw : DEFAULT_TRANSCRIPT_DETAIL_MODE;
  } catch {
    return DEFAULT_TRANSCRIPT_DETAIL_MODE;
  }
}

export function saveTranscriptDetailMode(
  mode: TranscriptDetailMode,
  storageKey = TRANSCRIPT_DETAIL_MODE_STORAGE_KEY
): void {
  try {
    if (typeof localStorage === 'undefined') return;
    if (mode === DEFAULT_TRANSCRIPT_DETAIL_MODE) {
      localStorage.removeItem(storageKey);
    } else {
      localStorage.setItem(storageKey, mode);
    }
  } catch {
    // ignore storage errors
  }
}

export interface RunningChatsInput {
  chats: Chat[];
  projects: Pick<Project, 'id' | 'name'>[];
  /** chatId -> stream start (epoch ms) for chats with a live stream. */
  runStartedAt: Record<string, number>;
  pendingPermissions: Pick<PermissionRequestEvent, 'chat_id' | 'created_at'>[];
  pendingApprovals: Pick<ApprovalRequestRecord, 'chat_id' | 'created_at'>[];
}

function parseTimestamp(value: string | null | undefined): number {
  const t = value ? Date.parse(value) : NaN;
  return Number.isFinite(t) ? t : 0;
}

/** Chats that are running or waiting on the user, needs_input first, then most recently started. */
export function deriveRunningChats(input: RunningChatsInput): RunningChatEntry[] {
  const inputSince = new Map<string, number>();
  const noteInput = (chatId: string | null | undefined, createdAt: string) => {
    if (!chatId) return;
    const t = parseTimestamp(createdAt);
    const prev = inputSince.get(chatId);
    inputSince.set(chatId, prev === undefined ? t : Math.min(prev, t));
  };
  for (const p of input.pendingPermissions) noteInput(p.chat_id, p.created_at);
  for (const a of input.pendingApprovals) noteInput(a.chat_id, a.created_at);

  const projectNames = new Map(input.projects.map((p) => [p.id, p.name]));
  const entries: RunningChatEntry[] = [];
  for (const chat of input.chats) {
    const streamStart = input.runStartedAt[chat.id];
    const needsInput = inputSince.has(chat.id);
    if (streamStart === undefined && !needsInput) continue;
    entries.push({
      chat,
      projectName: chat.project_id ? (projectNames.get(chat.project_id) ?? null) : null,
      status: needsInput ? 'needs_input' : 'running',
      startedAt: streamStart ?? inputSince.get(chat.id) ?? 0
    });
  }
  return entries.sort((a, b) => {
    if (a.status !== b.status) return a.status === 'needs_input' ? -1 : 1;
    return b.startedAt - a.startedAt;
  });
}
