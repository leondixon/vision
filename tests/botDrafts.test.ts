import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  BOT_BUILDER_DRAFTS_STORAGE_KEY,
  createBotDraftSession,
  draftDisplayName,
  draftDisplaySubtitle,
  draftToPersonaInput,
  loadBotDraftSessions,
  saveBotDraftSessions,
  summarizePrompt,
  type BotDraftSession
} from '../src/lib/botDrafts';
import type { PersonaBuilderDraft, TeamPersona } from '../src/lib/teamTypes';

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

function sampleDraft(overrides?: Partial<PersonaBuilderDraft>): PersonaBuilderDraft {
  return {
    name: 'Vex',
    role: 'Code Reviewer',
    initials: 'VX',
    accent: '#3fb950',
    avatar: 'vanguard',
    systemPrompt: 'You review pull requests for bugs.',
    runtime: 'acp',
    agentId: 'claude',
    model: 'opus',
    scheduleMinutes: 60,
    sources: ['linear', 'chats'],
    enabled: true,
    ...overrides
  };
}

function samplePersona(): TeamPersona {
  return {
    id: 'persona-vex',
    name: 'Vex',
    role: 'Code Reviewer',
    initials: 'VX',
    accent: '#3fb950',
    avatar: 'vanguard',
    status: 'online',
    systemPrompt: 'You review pull requests for bugs.',
    enabled: true,
    scheduleMinutes: 60,
    sources: ['linear', 'chats'],
    lastRunAt: null,
    isBuiltin: false,
    runtime: 'acp',
    agentId: 'claude',
    model: 'opus',
    workspaceDir: '/tmp/vex',
    lastError: null
  };
}

describe('botDrafts helpers', () => {
  test('creates a draft session immediately from an initial prompt', () => {
    const session = createBotDraftSession(
      '   Build a PR reviewer\nwho catches race conditions and flaky tests   ',
      { id: 'draft-1', sessionId: 'bld-1', now: '2026-12-16T22:00:00Z' }
    );

    expect(session.id).toBe('draft-1');
    expect(session.sessionId).toBe('bld-1');
    expect(session.promptSummary).toBe('Build a PR reviewer who catches race conditions…');
    expect(draftDisplayName(session)).toBe('New Bot');
    expect(draftDisplaySubtitle(session)).toBe('Build a PR reviewer who catches race conditions…');
  });

  test('derives display name and subtitle across shaping, ready, and creating states', () => {
    const base = createBotDraftSession('Review PRs', { id: 'draft-1', sessionId: 'bld-1' });

    expect(draftDisplaySubtitle({ ...base, thinking: true })).toBe('Shaping…');
    expect(draftDisplaySubtitle({ ...base, creating: true })).toBe('Creating…');

    const shaped: BotDraftSession = {
      ...base,
      currentDraft: sampleDraft()
    };
    expect(draftDisplayName(shaped)).toBe('Vex');
    expect(draftDisplaySubtitle(shaped)).toBe('Code Reviewer');
    expect(draftDisplaySubtitle({ ...shaped, thinking: true })).toBe('Shaping…');
    expect(draftDisplaySubtitle({ ...shaped, creating: true })).toBe('Creating…');
  });

  test('persists active draft bots and excludes finalized or empty drafts', () => {
    const active: BotDraftSession = {
      ...createBotDraftSession('Build a QA bot', { id: 'draft-qa', sessionId: 'bld-qa' }),
      entries: [
        { id: 'u-1', role: 'user', content: 'Build a QA bot' },
        {
          id: 'a-1',
          role: 'assistant',
          content: 'Drafted Kira.',
          draft: sampleDraft({ name: 'Kira', role: 'QA Engineer' }),
          suggestions: ['Create this persona']
        }
      ],
      currentDraft: sampleDraft({ name: 'Kira', role: 'QA Engineer' }),
      inputText: 'Check accessibility too',
      thinking: true,
      creating: false,
      hasUnread: true
    };
    const empty = createBotDraftSession('No entries yet', { id: 'draft-empty' });
    const finalized: BotDraftSession = {
      ...createBotDraftSession('Build Vex', { id: 'draft-done' }),
      entries: [{ id: 'u-2', role: 'user', content: 'Build Vex' }],
      currentDraft: sampleDraft(),
      createdPersona: samplePersona()
    };

    saveBotDraftSessions([active, empty, finalized]);

    const restored = loadBotDraftSessions();
    expect(restored).toHaveLength(1);
    expect(restored[0].id).toBe('draft-qa');
    expect(restored[0].sessionId).toBe('bld-qa');
    expect(restored[0].currentDraft?.name).toBe('Kira');
    expect(restored[0].inputText).toBe('Check accessibility too');
    // Transient runtime flags are always reset on reload
    expect(restored[0].thinking).toBe(false);
    expect(restored[0].creating).toBe(false);
    expect(restored[0].hasUnread).toBe(false);
    expect(restored[0].entries).toHaveLength(2);

    // Clearing all active drafts removes the storage key cleanly
    saveBotDraftSessions([finalized]);
    expect(localStorage.getItem(BOT_BUILDER_DRAFTS_STORAGE_KEY)).toBeNull();
  });

  test('guards against malformed storage payloads', () => {
    localStorage.setItem(BOT_BUILDER_DRAFTS_STORAGE_KEY, '{broken');
    expect(loadBotDraftSessions()).toEqual([]);

    localStorage.setItem(
      BOT_BUILDER_DRAFTS_STORAGE_KEY,
      JSON.stringify([
        null,
        { id: 'no-entries', entries: [] },
        {
          id: 'valid-mid-flight',
          entries: [{ id: 'u-1', role: 'user', content: 'Watch CI deploys' }]
        }
      ])
    );
    const restored = loadBotDraftSessions();
    expect(restored).toHaveLength(1);
    expect(restored[0].id).toBe('valid-mid-flight');
    expect(restored[0].promptSummary).toBe('Watch CI deploys');
    expect(restored[0].currentDraft).toBeNull();
  });

  test('maps builder draft to UpsertPersonaInput cleanly for llm vs acp runtimes', () => {
    const llmInput = draftToPersonaInput(
      sampleDraft({ runtime: 'llm', agentId: 'claude', model: 'opus' })
    );
    expect(llmInput.runtime).toBe('llm');
    expect(llmInput.agentId).toBeNull();
    expect(llmInput.model).toBeNull();

    const acpInput = draftToPersonaInput(sampleDraft({ runtime: 'acp', agentId: 'claude', model: 'opus' }));
    expect(acpInput.runtime).toBe('acp');
    expect(acpInput.agentId).toBe('claude');
    expect(acpInput.model).toBe('opus');
  });

  test('summarizePrompt normalizes whitespace and truncates cleanly', () => {
    expect(summarizePrompt('   ')).toBe('Draft bot');
    expect(summarizePrompt('Short prompt')).toBe('Short prompt');
    expect(summarizePrompt('a'.repeat(60), 20)).toBe(`${'a'.repeat(19)}…`);
  });
});
