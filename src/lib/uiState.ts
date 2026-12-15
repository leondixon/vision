import {
  ACTIVE_CHAT_STORAGE_KEY,
  loadActiveChatId,
  saveActiveChatId
} from './chatStreams';

export const UI_STATE_STORAGE_KEY = 'clankers.uiState';
export const COMPOSER_DRAFTS_STORAGE_KEY = 'clankers.composerDrafts';
export const CHAT_DRAWER_STATES_STORAGE_KEY = 'clankers.chatDrawerStates';
export const NEW_CHAT_DRAFT_KEY = '__new__';

const MAX_STORED_DRAFTS = 50;
const MAX_STORED_DRAWER_STATES = 100;

export type ContextDrawerTab = 'home' | 'linear' | 'slack' | 'diff' | 'swarm' | 'sidechat';
export type SettingsTab = 'general' | 'agents' | 'providers' | 'integrations' | 'brain';
export type WorkspaceView = 'chat' | 'team';
export type SidebarTab = 'chats' | 'team';

export interface ChatDrawerState {
  open: boolean;
  tab: ContextDrawerTab;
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
    value === 'linear' ||
    value === 'slack' ||
    value === 'diff' ||
    value === 'swarm' ||
    value === 'sidechat'
  );
}

function isSettingsTab(value: unknown): value is SettingsTab {
  return (
    value === 'general' ||
    value === 'agents' ||
    value === 'providers' ||
    value === 'integrations' ||
    value === 'brain'
  );
}

function isWorkspaceView(value: unknown): value is WorkspaceView {
  return value === 'chat' || value === 'team';
}

function isSidebarTab(value: unknown): value is SidebarTab {
  return value === 'chats' || value === 'team';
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
    if (!parsed || typeof parsed !== 'object') {
      return { ...DEFAULT_UI_STATE, activeChatId: legacyActiveChatId };
    }

    const activeChatId =
      'activeChatId' in parsed
        ? normalizeChatId((parsed as Record<string, unknown>).activeChatId)
        : legacyActiveChatId;

    return {
      activeChatId,
      contextDrawerOpen: Boolean((parsed as Record<string, unknown>).contextDrawerOpen),
      contextDrawerTab: isContextDrawerTab((parsed as Record<string, unknown>).contextDrawerTab)
        ? ((parsed as Record<string, unknown>).contextDrawerTab as ContextDrawerTab)
        : DEFAULT_UI_STATE.contextDrawerTab,
      settingsOpen: Boolean((parsed as Record<string, unknown>).settingsOpen),
      settingsTab: isSettingsTab((parsed as Record<string, unknown>).settingsTab)
        ? ((parsed as Record<string, unknown>).settingsTab as SettingsTab)
        : DEFAULT_UI_STATE.settingsTab,
      workspaceView: isWorkspaceView((parsed as Record<string, unknown>).workspaceView)
        ? ((parsed as Record<string, unknown>).workspaceView as WorkspaceView)
        : DEFAULT_UI_STATE.workspaceView,
      sidebarTab: isSidebarTab((parsed as Record<string, unknown>).sidebarTab)
        ? ((parsed as Record<string, unknown>).sidebarTab as SidebarTab)
        : DEFAULT_UI_STATE.sidebarTab
    };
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
    settingsOpen: Boolean(state.settingsOpen),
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

function normalizeDrawerState(value: unknown): ChatDrawerState | null {
  if (!value || typeof value !== 'object') return null;
  const obj = value as Record<string, unknown>;
  return {
    open: Boolean(obj.open),
    tab: isContextDrawerTab(obj.tab) ? obj.tab : DEFAULT_CHAT_DRAWER_STATE.tab
  };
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
  const normalized: ChatDrawerState = {
    open: Boolean(state.open),
    tab: isContextDrawerTab(state.tab) ? state.tab : DEFAULT_CHAT_DRAWER_STATE.tab
  };
  const map = loadChatDrawerStateMap(storageKey);
  if (!normalized.open && normalized.tab === DEFAULT_CHAT_DRAWER_STATE.tab) {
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
