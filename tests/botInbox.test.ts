import { describe, expect, test } from 'bun:test';
import {
  extractUiCommand,
  isInboxPending,
  parseDrawerRequest,
  resolveInboxBot,
  toastVariantForTone,
  uiSnapshotKey
} from '../src/lib/botInbox';
import type { TeamPersona } from '../src/lib/teamTypes';

const pm = { id: 'pm', name: 'PM Bot' } as TeamPersona;

describe('resolveInboxBot', () => {
  test('matches a team persona by stripping the team: prefix', () => {
    expect(resolveInboxBot('team:pm', [pm])).toEqual({ name: 'PM Bot', persona: pm });
  });

  test('falls back to "Bot" for unknown personas and non-team creators', () => {
    expect(resolveInboxBot('team:ghost', [pm])).toEqual({ name: 'Bot', persona: null });
    expect(resolveInboxBot('cli', [pm])).toEqual({ name: 'Bot', persona: null });
  });

  test('returns null when the user created the chat', () => {
    expect(resolveInboxBot(null, [pm])).toBeNull();
    expect(resolveInboxBot('  ', [pm])).toBeNull();
  });
});

describe('isInboxPending', () => {
  test('only pending, unarchived chats are in the inbox', () => {
    expect(isInboxPending({ inbox_state: 'pending' })).toBe(true);
    expect(isInboxPending({ inbox_state: 'pending', archived: true })).toBe(false);
    expect(isInboxPending({ inbox_state: 'accepted' })).toBe(false);
    expect(isInboxPending({})).toBe(false);
  });
});

describe('extractUiCommand', () => {
  const command = { action: 'open', target: 'chat', id: 'c1' };

  test('reads flat, payload-wrapped and bare payload commands', () => {
    expect(extractUiCommand({ type: 'ui_command', command })).toEqual(command);
    expect(extractUiCommand({ type: 'ui_command', payload: { command } })).toEqual(command);
    expect(extractUiCommand({ type: 'ui_command', payload: command })).toEqual(command);
  });

  test('rejects commands without an action', () => {
    expect(extractUiCommand({ type: 'ui_command' })).toBeNull();
    expect(extractUiCommand({ type: 'ui_command', command: { action: ' ' } })).toBeNull();
  });
});

describe('parseDrawerRequest', () => {
  test('maps tabs, aliases and close keywords', () => {
    expect(parseDrawerRequest('diff')).toEqual({ kind: 'open', tab: 'diff' });
    expect(parseDrawerRequest('Clank')).toEqual({ kind: 'open', tab: 'swarm' });
    expect(parseDrawerRequest('none')).toEqual({ kind: 'close' });
    expect(parseDrawerRequest('bogus')).toBeNull();
    expect(parseDrawerRequest(undefined)).toBeNull();
  });
});

describe('toastVariantForTone', () => {
  test('maps CLI tones onto toast variants', () => {
    expect(toastVariantForTone('success')).toBe('success');
    expect(toastVariantForTone('warning')).toBe('error');
    expect(toastVariantForTone(null)).toBe('info');
  });
});

describe('uiSnapshotKey', () => {
  test('ignores updated_at so timestamps alone never trigger a report', () => {
    const base = { workspace_view: 'chat', active_chat_id: 'c1' };
    expect(uiSnapshotKey({ ...base, updated_at: 'a' })).toBe(uiSnapshotKey({ ...base, updated_at: 'b' }));
    expect(uiSnapshotKey(base)).not.toBe(uiSnapshotKey({ ...base, active_chat_id: 'c2' }));
  });
});
