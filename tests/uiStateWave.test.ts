import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  deriveRunningChats,
  loadTranscriptDetailMode,
  nextTranscriptDetailMode,
  saveTranscriptDetailMode,
  TRANSCRIPT_DETAIL_MODE_STORAGE_KEY
} from '../src/lib/uiState';
import type { Chat } from '../src/lib/types';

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

describe('transcript detail mode', () => {
  test('cycles normal -> thinking -> verbose -> normal', () => {
    expect(nextTranscriptDetailMode('normal')).toBe('thinking');
    expect(nextTranscriptDetailMode('thinking')).toBe('verbose');
    expect(nextTranscriptDetailMode('verbose')).toBe('normal');
  });

  test('defaults to normal and persists other modes', () => {
    expect(loadTranscriptDetailMode()).toBe('normal');
    saveTranscriptDetailMode('verbose');
    expect(loadTranscriptDetailMode()).toBe('verbose');
    saveTranscriptDetailMode('normal');
    expect(localStorage.getItem(TRANSCRIPT_DETAIL_MODE_STORAGE_KEY)).toBeNull();
  });

  test('ignores unknown stored values', () => {
    localStorage.setItem(TRANSCRIPT_DETAIL_MODE_STORAGE_KEY, 'loud');
    expect(loadTranscriptDetailMode()).toBe('normal');
  });
});

function chat(id: string, projectId: string | null = null): Chat {
  return {
    id,
    title: id,
    model: 'm',
    agent_id: 'agy',
    project_id: projectId,
    branch: null,
    worktree_path: null,
    handoff_from_chat_id: null,
    pinned: false,
    last_message_preview: '',
    last_message_at: '',
    created_at: '',
    updated_at: ''
  };
}

describe('deriveRunningChats', () => {
  const chats = [chat('a', 'p1'), chat('b', 'p2'), chat('c'), chat('idle')];
  const projects = [
    { id: 'p1', name: 'Alpha' },
    { id: 'p2', name: 'Beta' }
  ];

  test('lists running and needs_input chats across projects, needs_input first then newest', () => {
    const result = deriveRunningChats({
      chats,
      projects,
      runStartedAt: { a: 1000, b: 3000 },
      pendingPermissions: [{ chat_id: 'c', created_at: '1970-01-01T00:00:02.000Z' }],
      pendingApprovals: []
    });
    expect(result.map((r) => [r.chat.id, r.status, r.startedAt, r.projectName])).toEqual([
      ['c', 'needs_input', 2000, null],
      ['b', 'running', 3000, 'Beta'],
      ['a', 'running', 1000, 'Alpha']
    ]);
  });

  test('a streaming chat waiting on an approval is needs_input but keeps its run start', () => {
    const result = deriveRunningChats({
      chats,
      projects,
      runStartedAt: { a: 1000 },
      pendingPermissions: [],
      pendingApprovals: [
        { chat_id: 'a', created_at: '1970-01-01T00:00:05.000Z' },
        { chat_id: null, created_at: '1970-01-01T00:00:06.000Z' }
      ]
    });
    expect(result).toHaveLength(1);
    expect(result[0]).toMatchObject({ status: 'needs_input', startedAt: 1000 });
  });
});
