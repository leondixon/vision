import { describe, expect, test } from 'bun:test';
import {
  extractChatDefaults,
  findMostRecentChat,
  loadLastChatDefaults,
  resolveInitialChatDefaults,
  resolveNewChatDefaults,
  saveLastChatDefaults,
  type ChatDefaults
} from '../src/lib/chatDefaults';
import type { Chat, Project, ProjectGitBranchesResponse } from '../src/lib/types';

function makeProject(overrides: Partial<Project> = {}): Project {
  return {
    id: 'proj-1',
    name: 'clankers',
    description: '',
    path: '/repo/clankers',
    color: '#6366f1',
    default_branch: 'main',
    default_use_worktree: false,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...overrides
  };
}

function makeChat(overrides: Partial<Chat> = {}): Chat {
  return {
    id: 'chat-1',
    title: 'Test chat',
    model: 'claude-opus-4-6',
    agent_id: 'claude',
    project_id: 'proj-1',
    branch: 'feat/auth',
    worktree_path: null,
    handoff_from_chat_id: null,
    pinned: false,
    last_message_preview: '',
    last_message_at: '2026-01-02T12:00:00Z',
    created_at: '2026-01-02T10:00:00Z',
    updated_at: '2026-01-02T12:00:00Z',
    ...overrides
  };
}

function makeBranchInfo(
  current: string,
  names: string[]
): ProjectGitBranchesResponse {
  return {
    is_git_repo: true,
    repo_root: '/repo/clankers',
    current_branch: current,
    branches: names.map((name) => ({
      name,
      is_current: name === current,
      is_worktree: false
    })),
    error: null
  };
}

describe('chatDefaults helpers', () => {
  test('saveLastChatDefaults and loadLastChatDefaults persist and guard against invalid data', () => {
    const storage = new Map<string, string>();
    const prevStorage = globalThis.localStorage;

    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      value: {
        getItem: (k: string) => storage.get(k) ?? null,
        setItem: (k: string, v: string) => {
          storage.set(k, v);
        }
      }
    });

    try {
      expect(loadLastChatDefaults('test.defaults')).toBeNull();

      const saved: ChatDefaults = {
        agentId: 'claude',
        model: 'claude-sonnet-4-6',
        projectId: 'proj-1',
        branch: 'feat/inherit',
        useWorktree: true
      };
      saveLastChatDefaults(saved, 'test.defaults');
      expect(loadLastChatDefaults('test.defaults')).toEqual(saved);

      // Explicit null projectId ("No repo") is preserved
      saveLastChatDefaults(
        {
          agentId: 'agy',
          model: 'neon',
          projectId: null,
          branch: null,
          useWorktree: false
        },
        'test.defaults'
      );
      expect(loadLastChatDefaults('test.defaults')).toEqual({
        agentId: 'agy',
        model: 'neon',
        projectId: null,
        branch: null,
        useWorktree: false
      });

      // Invalid JSON returns null safely
      storage.set('test.defaults', '{not valid json');
      expect(loadLastChatDefaults('test.defaults')).toBeNull();
    } finally {
      Object.defineProperty(globalThis, 'localStorage', {
        configurable: true,
        value: prevStorage
      });
    }
  });

  test('findMostRecentChat picks the most recently active chat even when an older chat is pinned first', () => {
    const oldPinned = makeChat({
      id: 'pinned-old',
      pinned: true,
      last_message_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z'
    });
    const recent = makeChat({
      id: 'recent',
      pinned: false,
      last_message_at: '2026-01-05T15:00:00Z',
      updated_at: '2026-01-05T15:00:00Z'
    });
    expect(findMostRecentChat([oldPinned, recent])?.id).toBe('recent');
  });

  test('extractChatDefaults inherits exact settings for normal chat and base branch for worktree chat', () => {
    const proj = makeProject({ id: 'proj-1', default_branch: 'main' });
    const branches = { 'proj-1': makeBranchInfo('main', ['main', 'feat/auth']) };

    const normalChat = makeChat({
      agent_id: 'claude',
      model: 'claude-opus-4-6',
      project_id: 'proj-1',
      branch: 'feat/auth',
      worktree_path: null
    });
    expect(extractChatDefaults(normalChat, [proj], branches)).toEqual({
      agentId: 'claude',
      model: 'claude-opus-4-6',
      projectId: 'proj-1',
      branch: 'feat/auth',
      useWorktree: false
    });

    const worktreeChat = makeChat({
      agent_id: 'agy',
      model: 'gemini-3-pro-high',
      project_id: 'proj-1',
      branch: 'clankers/fix-login-9f2a',
      worktree_path: '/tmp/wt/fix-login'
    });
    expect(extractChatDefaults(worktreeChat, [proj], branches)).toEqual({
      agentId: 'agy',
      model: 'gemini-3-pro-high',
      projectId: 'proj-1',
      branch: 'main',
      useWorktree: true
    });
  });

  test('resolveNewChatDefaults inherits active chat settings on New Chat and overrides only repo when presetProjectId is passed', () => {
    const proj1 = makeProject({ id: 'proj-1', default_branch: 'main', default_use_worktree: false });
    const proj2 = makeProject({
      id: 'proj-2',
      name: 'other',
      default_branch: 'develop',
      default_use_worktree: true
    });
    const branches = {
      'proj-1': makeBranchInfo('main', ['main', 'feat/auth']),
      'proj-2': makeBranchInfo('develop', ['main', 'develop'])
    };
    const activeChat = makeChat({
      agent_id: 'claude',
      model: 'claude-opus-4-6',
      project_id: 'proj-1',
      branch: 'feat/auth',
      worktree_path: null
    });
    const stalePending: ChatDefaults = {
      agentId: 'agy',
      model: 'neon',
      projectId: null,
      branch: null,
      useWorktree: false
    };

    // Clicking "New Chat" / Cmd+N (presetProjectId === undefined) inherits everything from activeChat
    expect(
      resolveNewChatDefaults({
        activeChat,
        currentPending: stalePending,
        projects: [proj1, proj2],
        projectBranches: branches
      })
    ).toEqual({
      agentId: 'claude',
      model: 'claude-opus-4-6',
      projectId: 'proj-1',
      branch: 'feat/auth',
      useWorktree: false
    });

    // Clicking another repo in sidebar inherits model & agent, switches repo + its branch/worktree defaults
    expect(
      resolveNewChatDefaults({
        presetProjectId: 'proj-2',
        activeChat,
        currentPending: stalePending,
        projects: [proj1, proj2],
        projectBranches: branches
      })
    ).toEqual({
      agentId: 'claude',
      model: 'claude-opus-4-6',
      projectId: 'proj-2',
      branch: 'develop',
      useWorktree: true
    });

    // Clicking New Chat when already on New Chat preserves currentPending
    const configuredPending: ChatDefaults = {
      agentId: 'claude',
      model: 'claude-sonnet-4-6',
      projectId: 'proj-2',
      branch: 'main',
      useWorktree: true
    };
    expect(
      resolveNewChatDefaults({
        activeChat: null,
        currentPending: configuredPending,
        projects: [proj1, proj2],
        projectBranches: branches
      })
    ).toEqual(configuredPending);
  });

  test('resolveInitialChatDefaults restores saved defaults, respects explicit No repo, and falls back to most recent chat', () => {
    const proj1 = makeProject({ id: 'proj-1', default_branch: 'main' });
    const recentChat = makeChat({
      agent_id: 'claude',
      model: 'claude-opus-4-6',
      project_id: 'proj-1',
      branch: 'feat/payments'
    });

    // When localStorage is empty, falls back to most recent chat
    expect(
      resolveInitialChatDefaults({
        savedDefaults: null,
        chats: [recentChat],
        projects: [proj1],
        fallbackAgentId: 'agy',
        fallbackModel: 'neon'
      })
    ).toEqual({
      agentId: 'claude',
      model: 'claude-opus-4-6',
      projectId: 'proj-1',
      branch: 'feat/payments',
      useWorktree: false
    });

    // When localStorage has explicit projectId: null ("No repo"), respects it
    expect(
      resolveInitialChatDefaults({
        savedDefaults: {
          agentId: 'agy',
          model: 'gemini-3-pro',
          projectId: null,
          branch: null,
          useWorktree: false
        },
        chats: [recentChat],
        projects: [proj1]
      })
    ).toEqual({
      agentId: 'agy',
      model: 'gemini-3-pro',
      projectId: null,
      branch: null,
      useWorktree: false
    });

    // When saved projectId was deleted, clears project/branch/worktree cleanly
    expect(
      resolveInitialChatDefaults({
        savedDefaults: {
          agentId: 'claude',
          model: 'claude-sonnet-4-6',
          projectId: 'deleted-proj',
          branch: 'feat/old',
          useWorktree: true
        },
        chats: [],
        projects: [proj1]
      })
    ).toEqual({
      agentId: 'claude',
      model: 'claude-sonnet-4-6',
      projectId: null,
      branch: null,
      useWorktree: false
    });
  });
});
