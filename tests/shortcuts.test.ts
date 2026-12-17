import { describe, expect, test } from 'bun:test';
import {
  DEFAULT_SHORTCUTS,
  SHORTCUTS_STORAGE_KEY,
  eventToAccelerator,
  findShortcutConflict,
  findShortcutForModelFamily,
  formatAccelerator,
  loadShortcuts,
  matchesAccelerator,
  resolveModelFamilyForShortcut,
  sanitizeShortcuts,
  saveShortcuts
} from '../src/lib/shortcuts';
import type { ModelFamily } from '../src/lib/models';

const SAMPLE_FAMILIES: ModelFamily[] = [
  {
    key: 'gemini 4 carbon',
    label: 'Gemini 4 Carbon',
    agentId: 'agy',
    isDefault: false,
    variants: { medium: 'carbon-medium' },
    supportedEfforts: [{ id: 'medium', label: 'Medium', modelId: 'carbon-medium' }],
    fallbackModelId: 'carbon-medium'
  },
  {
    key: 'gemini 4 neon',
    label: 'Gemini 4 Neon',
    agentId: 'agy',
    isDefault: true,
    variants: { medium: 'neon-medium' },
    supportedEfforts: [{ id: 'medium', label: 'Medium', modelId: 'neon-medium' }],
    fallbackModelId: 'neon-medium'
  },
  {
    key: 'claude fable',
    label: 'Claude Fable',
    agentId: 'claude',
    isDefault: false,
    variants: { medium: 'fable-medium' },
    supportedEfforts: [{ id: 'medium', label: 'Medium', modelId: 'fable-medium' }],
    fallbackModelId: 'fable-medium'
  },
  {
    key: 'claude opus',
    label: 'Claude Opus',
    agentId: 'claude',
    isDefault: false,
    variants: { medium: 'opus-medium' },
    supportedEfforts: [{ id: 'medium', label: 'Medium', modelId: 'opus-medium' }],
    fallbackModelId: 'opus-medium'
  }
];

function makeKeyEvent(
  overrides: Partial<Pick<KeyboardEvent, 'code' | 'key' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>>
) {
  return {
    code: '',
    key: '',
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...overrides
  };
}

describe('shortcuts', () => {
  test('defaults map Cmd+1..4 to Neon, Opus, Fable, Carbon in chat scope', () => {
    expect(DEFAULT_SHORTCUTS.map((s) => [s.keys, s.scope, s.action])).toEqual([
      ['CommandOrControl+1', 'chat', { type: 'select-model', model: 'neon' }],
      ['CommandOrControl+2', 'chat', { type: 'select-model', model: 'opus' }],
      ['CommandOrControl+3', 'chat', { type: 'select-model', model: 'fable' }],
      ['CommandOrControl+4', 'chat', { type: 'select-model', model: 'carbon' }]
    ]);
  });

  test('matchesAccelerator respects Mac metaKey vs non-Mac ctrlKey', () => {
    const macCmd1 = makeKeyEvent({ code: 'Digit1', key: '1', metaKey: true });
    const winCtrl1 = makeKeyEvent({ code: 'Digit1', key: '1', ctrlKey: true });
    const bare1 = makeKeyEvent({ code: 'Digit1', key: '1' });

    expect(matchesAccelerator(macCmd1, 'CommandOrControl+1', true)).toBe(true);
    expect(matchesAccelerator(winCtrl1, 'CommandOrControl+1', true)).toBe(false);
    expect(matchesAccelerator(winCtrl1, 'CommandOrControl+1', false)).toBe(true);
    expect(matchesAccelerator(macCmd1, 'CommandOrControl+1', false)).toBe(false);
    expect(matchesAccelerator(bare1, 'CommandOrControl+1', true)).toBe(false);
  });

  test('eventToAccelerator validates modifiers and canonicalizes combos', () => {
    expect(eventToAccelerator(makeKeyEvent({ code: 'MetaLeft', key: 'Meta', metaKey: true }), true)).toEqual({
      accelerator: null,
      error: null
    });

    const bare = eventToAccelerator(makeKeyEvent({ code: 'KeyA', key: 'a' }), true);
    expect(bare.accelerator).toBeNull();
    expect(bare.error).toBeTruthy();

    const valid = eventToAccelerator(
      makeKeyEvent({ code: 'Digit5', key: '5', metaKey: true, shiftKey: true }),
      true
    );
    expect(valid).toEqual({ accelerator: 'CommandOrControl+Shift+5', error: null });
  });

  test('formatAccelerator renders Mac symbols and Windows/Linux labels', () => {
    expect(formatAccelerator('CommandOrControl+1', true)).toBe('⌘1');
    expect(formatAccelerator('CommandOrControl+Shift+T', true)).toBe('⌘⇧T');
    expect(formatAccelerator('CommandOrControl+1', false)).toBe('Ctrl+1');
    expect(formatAccelerator('CommandOrControl+Shift+T', false)).toBe('Ctrl+Shift+T');
  });

  test('resolveModelFamilyForShortcut resolves default aliases to unified families', () => {
    expect(resolveModelFamilyForShortcut('neon', SAMPLE_FAMILIES)?.label).toBe('Gemini 4 Neon');
    expect(resolveModelFamilyForShortcut('opus', SAMPLE_FAMILIES)?.label).toBe('Claude Opus');
    expect(resolveModelFamilyForShortcut('fable', SAMPLE_FAMILIES)?.label).toBe('Claude Fable');
    expect(resolveModelFamilyForShortcut('carbon', SAMPLE_FAMILIES)?.label).toBe('Gemini 4 Carbon');
    expect(resolveModelFamilyForShortcut('unknown-model', SAMPLE_FAMILIES)).toBeNull();
  });

  test('findShortcutForModelFamily maps model families to their configured chat shortcuts', () => {
    const neon = SAMPLE_FAMILIES.find((f) => f.key === 'gemini 4 neon')!;
    const opus = SAMPLE_FAMILIES.find((f) => f.key === 'claude opus')!;
    expect(findShortcutForModelFamily(neon, SAMPLE_FAMILIES, DEFAULT_SHORTCUTS)?.keys).toBe(
      'CommandOrControl+1'
    );
    expect(findShortcutForModelFamily(opus, SAMPLE_FAMILIES, DEFAULT_SHORTCUTS)?.keys).toBe(
      'CommandOrControl+2'
    );
  });

  test('findShortcutConflict detects custom and built-in collisions', () => {
    const customHit = findShortcutConflict('CommandOrControl+1', 'chat', DEFAULT_SHORTCUTS);
    expect(customHit?.kind).toBe('custom');

    const excluded = findShortcutConflict('CommandOrControl+1', 'chat', DEFAULT_SHORTCUTS, 'model-neon');
    expect(excluded).toBeNull();

    const builtinHit = findShortcutConflict('CommandOrControl+K', 'global', DEFAULT_SHORTCUTS);
    expect(builtinHit?.kind).toBe('builtin');
  });

  test('loadShortcuts and saveShortcuts round-trip and sanitize invalid entries', () => {
    const map = new Map<string, string>();
    const storage = {
      getItem: (k: string) => map.get(k) ?? null,
      setItem: (k: string, v: string) => {
        map.set(k, v);
      }
    };

    expect(loadShortcuts(storage)).toEqual(DEFAULT_SHORTCUTS);

    const custom = [
      ...DEFAULT_SHORTCUTS,
      {
        id: 'theme-toggle',
        keys: 'CommandOrControl+Shift+L',
        scope: 'global' as const,
        action: { type: 'command' as const, command: 'toggle-theme' as const },
        enabled: true
      }
    ];
    saveShortcuts(storage, custom);
    expect(map.has(SHORTCUTS_STORAGE_KEY)).toBe(true);
    expect(loadShortcuts(storage)).toEqual(custom);

    const sanitized = sanitizeShortcuts([
      { id: 'bad-action', keys: 'CommandOrControl+9', scope: 'global', action: { type: 'bogus' }, enabled: true },
      { id: 'ok', keys: 'Mod+5', scope: 'chat', action: { type: 'select-model', model: 'sonnet' }, enabled: true }
    ]);
    expect(sanitized).toEqual([
      {
        id: 'ok',
        keys: 'CommandOrControl+5',
        scope: 'chat',
        action: { type: 'select-model', model: 'sonnet' },
        enabled: true
      }
    ]);
  });
});
