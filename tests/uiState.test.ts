import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  CHAT_DRAWER_STATES_STORAGE_KEY,
  clearChatDrawerState,
  clearComposerDraft,
  COMPOSER_DRAFTS_STORAGE_KEY,
  DEFAULT_CHAT_DRAWER_STATE,
  DEFAULT_UI_STATE,
  loadChatDrawerState,
  loadComposerDraft,
  loadUiState,
  moveChatDrawerState,
  sanitizeUiState,
  saveChatDrawerState,
  saveComposerDraft,
  saveUiState,
  UI_STATE_STORAGE_KEY
} from '../src/lib/uiState';
import { ACTIVE_CHAT_STORAGE_KEY, saveActiveChatId } from '../src/lib/chatStreams';

class MemoryStorage {
  private map = new Map<string, string>();
  getItem(key: string): string | null {
    return this.map.has(key) ? this.map.get(key)! : null;
  }
  setItem(key: string, value: string): void {
    this.map.set(key, String(value));
  }
  removeItem(key: string): void {
    this.map.delete(key);
  }
  clear(): void {
    this.map.clear();
  }
}

const originalLocalStorage = globalThis.localStorage;

beforeEach(() => {
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: new MemoryStorage()
  });
});

afterEach(() => {
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: originalLocalStorage
  });
});

describe('uiState persistence helpers', () => {
  test('saves and restores full UI state and keeps legacy activeChatId in sync', () => {
    saveUiState({
      activeChatId: 'chat-42',
      contextDrawerOpen: true,
      contextDrawerTab: 'diff',
      settingsOpen: true,
      settingsTab: 'providers',
      workspaceView: 'team',
      sidebarTab: 'team'
    });

    expect(loadUiState()).toEqual({
      activeChatId: 'chat-42',
      contextDrawerOpen: true,
      contextDrawerTab: 'diff',
      // settingsOpen is intentionally never restored as true across reloads
      settingsOpen: false,
      settingsTab: 'providers',
      workspaceView: 'team',
      sidebarTab: 'team'
    });
    expect(localStorage.getItem(ACTIVE_CHAT_STORAGE_KEY)).toBe('chat-42');

    // Explicitly returning to new chat clears activeChatId in both keys
    saveUiState({
      activeChatId: null,
      contextDrawerOpen: false,
      contextDrawerTab: 'slack',
      settingsOpen: false,
      settingsTab: 'agents',
      workspaceView: 'chat',
      sidebarTab: 'chats'
    });

    expect(loadUiState()).toEqual({
      activeChatId: null,
      contextDrawerOpen: false,
      contextDrawerTab: 'slack',
      settingsOpen: false,
      settingsTab: 'agents',
      workspaceView: 'chat',
      sidebarTab: 'chats'
    });
    expect(localStorage.getItem(ACTIVE_CHAT_STORAGE_KEY)).toBeNull();
  });

  test('falls back to legacy activeChatId when uiState has not been saved yet', () => {
    saveActiveChatId('legacy-chat-1');
    expect(loadUiState()).toEqual({
      ...DEFAULT_UI_STATE,
      activeChatId: 'legacy-chat-1'
    });
  });

  test('guards against malformed JSON and invalid enum values', () => {
    localStorage.setItem(UI_STATE_STORAGE_KEY, '{not-json');
    expect(loadUiState()).toEqual(DEFAULT_UI_STATE);

    localStorage.setItem(
      UI_STATE_STORAGE_KEY,
      JSON.stringify({
        activeChatId: '  chat-9  ',
        contextDrawerOpen: 1,
        contextDrawerTab: 'invalid-tab',
        settingsOpen: true,
        settingsTab: 'unknown',
        workspaceView: 'board',
        sidebarTab: 42
      })
    );
    expect(loadUiState()).toEqual({
      activeChatId: 'chat-9',
      contextDrawerOpen: true,
      contextDrawerTab: 'home',
      settingsOpen: false,
      settingsTab: 'general',
      workspaceView: 'chat',
      sidebarTab: 'chats'
    });

    // sanitizeUiState also always forces settingsOpen: false
    expect(sanitizeUiState({ settingsOpen: true, settingsTab: 'brain' })).toEqual({
      ...DEFAULT_UI_STATE,
      settingsOpen: false,
      settingsTab: 'brain'
    });
  });

  test('keeps the approvals settings tab so openSettings("approvals") survives a reload', () => {
    expect(sanitizeUiState({ settingsTab: 'approvals' }).settingsTab).toBe('approvals');
  });

  test('migrates the retired team drawer tab to home and defaults the new view fields', () => {
    localStorage.setItem(
      UI_STATE_STORAGE_KEY,
      JSON.stringify({
        activeChatId: 'chat-1',
        contextDrawerOpen: true,
        contextDrawerTab: 'team',
        settingsOpen: false,
        settingsTab: 'general'
      })
    );
    expect(loadUiState()).toEqual({
      activeChatId: 'chat-1',
      contextDrawerOpen: true,
      contextDrawerTab: 'home',
      settingsOpen: false,
      settingsTab: 'general',
      workspaceView: 'chat',
      sidebarTab: 'chats'
    });

    localStorage.setItem(
      CHAT_DRAWER_STATES_STORAGE_KEY,
      JSON.stringify({ 'chat-1': { open: true, tab: 'team' } })
    );
    expect(loadChatDrawerState('chat-1')).toEqual({ open: true, tab: 'home' });
  });

  test('persists, isolates, and clears composer drafts per chat and for new chat', () => {
    saveComposerDraft(null, 'Draft for new chat');
    saveComposerDraft('chat-a', 'Draft for A');
    saveComposerDraft('chat-b', 'Draft for B');

    expect(loadComposerDraft(null)).toBe('Draft for new chat');
    expect(loadComposerDraft('chat-a')).toBe('Draft for A');
    expect(loadComposerDraft('chat-b')).toBe('Draft for B');

    clearComposerDraft('chat-a');
    expect(loadComposerDraft('chat-a')).toBe('');
    expect(loadComposerDraft(null)).toBe('Draft for new chat');
    expect(loadComposerDraft('chat-b')).toBe('Draft for B');

    clearComposerDraft(null);
    clearComposerDraft('chat-b');
    expect(localStorage.getItem(COMPOSER_DRAFTS_STORAGE_KEY)).toBeNull();
  });

  test('persists, isolates, moves, and clears side window state per chat', () => {
    expect(loadChatDrawerState('chat-a')).toEqual(DEFAULT_CHAT_DRAWER_STATE);
    expect(loadChatDrawerState(null)).toEqual(DEFAULT_CHAT_DRAWER_STATE);

    saveChatDrawerState('chat-a', { open: true, tab: 'swarm' });
    saveChatDrawerState('chat-b', { open: true, tab: 'linear' });
    saveChatDrawerState(null, { open: true, tab: 'slack' });

    expect(loadChatDrawerState('chat-a')).toEqual({ open: true, tab: 'swarm' });
    expect(loadChatDrawerState('chat-b')).toEqual({ open: true, tab: 'linear' });
    expect(loadChatDrawerState(null)).toEqual({ open: true, tab: 'slack' });
    expect(loadChatDrawerState('chat-c')).toEqual(DEFAULT_CHAT_DRAWER_STATE);

    // Moving new-chat drawer state when the new chat gets persisted
    moveChatDrawerState(null, 'chat-new-1');
    expect(loadChatDrawerState(null)).toEqual(DEFAULT_CHAT_DRAWER_STATE);
    expect(loadChatDrawerState('chat-new-1')).toEqual({ open: true, tab: 'slack' });

    // Clearing removes entries cleanly
    clearChatDrawerState('chat-a');
    clearChatDrawerState('chat-b');
    clearChatDrawerState('chat-new-1');
    expect(loadChatDrawerState('chat-a')).toEqual(DEFAULT_CHAT_DRAWER_STATE);
    expect(localStorage.getItem(CHAT_DRAWER_STATES_STORAGE_KEY)).toBeNull();
  });

  test('persists and isolates activeDocPath per chat drawer state', () => {
    saveChatDrawerState('chat-a', { open: true, tab: 'docs', activeDocPath: 'docs/plan.md' });
    saveChatDrawerState('chat-b', { open: true, tab: 'docs', activeDocPath: 'README.md' });

    expect(loadChatDrawerState('chat-a')).toEqual({
      open: true,
      tab: 'docs',
      activeDocPath: 'docs/plan.md'
    });
    expect(loadChatDrawerState('chat-b')).toEqual({
      open: true,
      tab: 'docs',
      activeDocPath: 'README.md'
    });

    // Closing the drawer still keeps the remembered document for that chat
    saveChatDrawerState('chat-a', { open: false, tab: 'home', activeDocPath: 'docs/plan.md' });
    expect(loadChatDrawerState('chat-a')).toEqual({
      open: false,
      tab: 'home',
      activeDocPath: 'docs/plan.md'
    });

    // Closing the document clears activeDocPath and removes default-only entries
    saveChatDrawerState('chat-a', { open: false, tab: 'home', activeDocPath: null });
    expect(loadChatDrawerState('chat-a')).toEqual(DEFAULT_CHAT_DRAWER_STATE);

    // Whitespace-only paths are ignored
    saveChatDrawerState('chat-b', { open: true, tab: 'docs', activeDocPath: '   ' });
    expect(loadChatDrawerState('chat-b')).toEqual({ open: true, tab: 'docs' });
  });
});
