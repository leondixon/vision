import type { ModelFamily } from './models';

export const SHORTCUTS_STORAGE_KEY = 'clankers.shortcuts.v1';

export type ShortcutScope = 'chat' | 'global';

export type ShortcutCommandId =
  | 'new-chat'
  | 'search'
  | 'settings'
  | 'toggle-sidebar'
  | 'toggle-panel'
  | 'toggle-theme'
  | 'view-team'
  | 'view-clanks'
  | 'cycle-transcript-detail'
  | 'side-chat'
  | 'stop-generation';

export type ShortcutAction =
  | { type: 'select-model'; model: string }
  | { type: 'command'; command: ShortcutCommandId };

export interface ShortcutBinding {
  id: string;
  /** Canonical Electron-style accelerator, e.g. `CommandOrControl+1`, `CommandOrControl+Shift+T`. */
  keys: string;
  scope: ShortcutScope;
  action: ShortcutAction;
  enabled: boolean;
}

export interface BuiltinShortcutInfo {
  id: string;
  label: string;
  description: string;
  keys: string;
  command: ShortcutCommandId;
  /** Delivered by Electron's native menu accelerator in the desktop app. */
  viaMenu: boolean;
}

export interface ShortcutCommandOption {
  id: ShortcutCommandId;
  label: string;
  description: string;
}

export const SHORTCUT_COMMAND_OPTIONS: ShortcutCommandOption[] = [
  { id: 'new-chat', label: 'New chat', description: 'Start a fresh chat.' },
  { id: 'search', label: 'Search & commands', description: 'Open the search and command palette.' },
  { id: 'toggle-sidebar', label: 'Toggle sidebar', description: 'Show or hide the left sidebar.' },
  { id: 'toggle-panel', label: 'Toggle right panel', description: 'Show or hide the context drawer.' },
  { id: 'toggle-theme', label: 'Toggle theme', description: 'Switch between light and dark appearance.' },
  { id: 'view-team', label: 'Open Team workspace', description: 'Switch to the Team workspace.' },
  { id: 'view-clanks', label: 'Open Clanks', description: 'View parallel Clank workspaces.' },
  { id: 'side-chat', label: 'Open side chat', description: 'Start a side chat in the right drawer.' },
  { id: 'cycle-transcript-detail', label: 'Cycle transcript detail', description: 'Rotate Normal, Thinking, and Verbose.' },
  { id: 'stop-generation', label: 'Stop generation', description: 'Interrupt the active streaming response.' },
  { id: 'settings', label: 'Open Settings', description: 'Open the Settings dialog.' }
];

export const BUILTIN_SHORTCUTS: BuiltinShortcutInfo[] = [
  { id: 'builtin-new-chat', label: 'New chat', description: 'Start a fresh chat', keys: 'CommandOrControl+N', command: 'new-chat', viaMenu: true },
  { id: 'builtin-search', label: 'Search & commands', description: 'Open command palette', keys: 'CommandOrControl+K', command: 'search', viaMenu: true },
  { id: 'builtin-sidebar', label: 'Toggle sidebar', description: 'Show or hide sidebar', keys: 'CommandOrControl+B', command: 'toggle-sidebar', viaMenu: true },
  { id: 'builtin-panel', label: 'Toggle right panel', description: 'Show or hide context drawer', keys: 'CommandOrControl+\\', command: 'toggle-panel', viaMenu: true },
  { id: 'builtin-stop', label: 'Stop generation', description: 'Stop streaming response', keys: 'CommandOrControl+.', command: 'stop-generation', viaMenu: true },
  { id: 'builtin-settings', label: 'Settings', description: 'Open Settings', keys: 'CommandOrControl+,', command: 'settings', viaMenu: true },
  { id: 'builtin-detail', label: 'Cycle transcript detail', description: 'Normal → Thinking → Verbose', keys: 'Control+O', command: 'cycle-transcript-detail', viaMenu: false },
  { id: 'builtin-side-chat', label: 'Side chat', description: 'Open side chat drawer', keys: 'CommandOrControl+;', command: 'side-chat', viaMenu: false }
];

export const DEFAULT_MODEL_ALIASES: { value: string; label: string }[] = [
  { value: 'neon', label: 'Gemini 4 Neon' },
  { value: 'opus', label: 'Claude Opus' },
  { value: 'fable', label: 'Claude Fable' },
  { value: 'carbon', label: 'Gemini 4 Carbon' },
  { value: 'sonnet', label: 'Claude Sonnet' },
  { value: 'haiku', label: 'Claude Haiku' },
  { value: 'hydrogen', label: 'Gemini 4 Hydrogen' }
];

export const DEFAULT_SHORTCUTS: ShortcutBinding[] = [
  {
    id: 'model-neon',
    keys: 'CommandOrControl+1',
    scope: 'chat',
    action: { type: 'select-model', model: 'neon' },
    enabled: true
  },
  {
    id: 'model-opus',
    keys: 'CommandOrControl+2',
    scope: 'chat',
    action: { type: 'select-model', model: 'opus' },
    enabled: true
  },
  {
    id: 'model-fable',
    keys: 'CommandOrControl+3',
    scope: 'chat',
    action: { type: 'select-model', model: 'fable' },
    enabled: true
  },
  {
    id: 'model-carbon',
    keys: 'CommandOrControl+4',
    scope: 'chat',
    action: { type: 'select-model', model: 'carbon' },
    enabled: true
  }
];

export function cloneDefaultShortcuts(): ShortcutBinding[] {
  return DEFAULT_SHORTCUTS.map((s) => ({ ...s, action: { ...s.action } }));
}

const CODE_TO_KEY: Record<string, string> = {
  Space: 'Space',
  ArrowUp: 'Up',
  ArrowDown: 'Down',
  ArrowLeft: 'Left',
  ArrowRight: 'Right',
  Enter: 'Return',
  Backspace: 'Backspace',
  Delete: 'Delete',
  Comma: ',',
  Period: '.',
  Slash: '/',
  Semicolon: ';',
  Quote: "'",
  BracketLeft: '[',
  BracketRight: ']',
  Backslash: '\\',
  Minus: '-',
  Equal: '=',
  Backquote: '`'
};

const KEY_TO_CODE: Record<string, string> = Object.fromEntries(
  Object.entries(CODE_TO_KEY).map(([code, key]) => [key.toLowerCase(), code])
);

export function acceleratorKeyFromEvent(e: Pick<KeyboardEvent, 'code' | 'key'>): string | null {
  const code = e.code || '';
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^F\d{1,2}$/.test(code)) return code;
  if (CODE_TO_KEY[code]) return CODE_TO_KEY[code];

  // Fallback for synthetic KeyboardEvents that only set `key`.
  const key = e.key || '';
  if (/^[a-zA-Z]$/.test(key)) return key.toUpperCase();
  if (/^\d$/.test(key)) return key;
  if (/^F\d{1,2}$/i.test(key)) return key.toUpperCase();
  if (key === ' ') return 'Space';
  if (KEY_TO_CODE[key.toLowerCase()]) return CODE_TO_KEY[KEY_TO_CODE[key.toLowerCase()]];
  return null;
}

export interface ParsedAccelerator {
  mod: boolean;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  key: string;
}

export function parseAccelerator(accel: string): ParsedAccelerator | null {
  const parts = accel
    .split('+')
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length === 0) return null;

  let mod = false;
  let ctrl = false;
  let alt = false;
  let shift = false;
  let key = '';

  for (const part of parts) {
    const lower = part.toLowerCase();
    if (lower === 'commandorcontrol' || lower === 'cmdorctrl' || lower === 'mod' || lower === 'command' || lower === 'cmd') {
      mod = true;
    } else if (lower === 'control' || lower === 'ctrl') {
      ctrl = true;
    } else if (lower === 'alt' || lower === 'option') {
      alt = true;
    } else if (lower === 'shift') {
      shift = true;
    } else {
      key = part.length === 1 ? part.toUpperCase() : part;
    }
  }

  if (!key) return null;
  return { mod, ctrl, alt, shift, key };
}

export function normalizeAccelerator(accel: string): string {
  const parsed = parseAccelerator(accel);
  if (!parsed) return accel.trim();
  const out: string[] = [];
  if (parsed.mod) out.push('CommandOrControl');
  if (parsed.ctrl) out.push('Control');
  if (parsed.alt) out.push('Alt');
  if (parsed.shift) out.push('Shift');
  out.push(parsed.key);
  return out.join('+');
}

export function eventToAccelerator(
  e: Pick<KeyboardEvent, 'code' | 'key' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>,
  isMac: boolean
): { accelerator: string | null; error: string | null } {
  if (['Meta', 'Control', 'Shift', 'Alt', 'OS'].includes(e.key)) {
    return { accelerator: null, error: null };
  }
  const key = acceleratorKeyFromEvent(e);
  if (!key) {
    return { accelerator: null, error: 'That key can’t be used. Try a letter, number, or symbol.' };
  }
  const mods: string[] = [];
  if (isMac ? e.metaKey : e.ctrlKey) mods.push('CommandOrControl');
  if (isMac && e.ctrlKey) mods.push('Control');
  if (e.altKey) mods.push('Alt');
  if (e.shiftKey) mods.push('Shift');

  if (!mods.some((m) => m !== 'Shift')) {
    return {
      accelerator: null,
      error: `Include ${isMac ? '⌘, ⌃, or ⌥' : 'Ctrl or Alt'} so the shortcut doesn’t clash with typing.`
    };
  }
  return { accelerator: [...mods, key].join('+'), error: null };
}

export function matchesAccelerator(
  e: Pick<KeyboardEvent, 'code' | 'key' | 'metaKey' | 'ctrlKey' | 'altKey' | 'shiftKey'>,
  accel: string,
  isMac: boolean
): boolean {
  const parsed = parseAccelerator(accel);
  if (!parsed) return false;

  const expectMeta = isMac ? parsed.mod : false;
  const expectCtrl = isMac ? parsed.ctrl : parsed.mod || parsed.ctrl;

  if (Boolean(e.metaKey) !== expectMeta) return false;
  if (Boolean(e.ctrlKey) !== expectCtrl) return false;
  if (Boolean(e.altKey) !== parsed.alt) return false;
  if (Boolean(e.shiftKey) !== parsed.shift) return false;

  const eventKey = acceleratorKeyFromEvent(e);
  if (!eventKey) return false;
  return eventKey.toLowerCase() === parsed.key.toLowerCase();
}

export function formatAccelerator(accel: string, isMac: boolean): string {
  const parts = accel
    .split('+')
    .map((p) => p.trim())
    .filter(Boolean);
  const map: Record<string, string> = isMac
    ? {
        commandorcontrol: '⌘',
        cmdorctrl: '⌘',
        mod: '⌘',
        command: '⌘',
        cmd: '⌘',
        control: '⌃',
        ctrl: '⌃',
        alt: '⌥',
        option: '⌥',
        shift: '⇧',
        space: 'Space',
        return: '↵',
        backspace: '⌫',
        delete: '⌦',
        up: '↑',
        down: '↓',
        left: '←',
        right: '→'
      }
    : {
        commandorcontrol: 'Ctrl',
        cmdorctrl: 'Ctrl',
        mod: 'Ctrl',
        command: 'Ctrl',
        cmd: 'Ctrl',
        control: 'Ctrl',
        ctrl: 'Ctrl',
        alt: 'Alt',
        option: 'Alt',
        shift: 'Shift',
        super: 'Win',
        space: 'Space',
        return: 'Enter'
      };
  const out = parts.map((p) => map[p.toLowerCase()] ?? p);
  return isMac ? out.join('') : out.join('+');
}

/**
 * Matches a model alias or family key (e.g. "neon", "opus", "fable", "carbon",
 * or a full ModelFamily.key / label) against the currently available unified model families.
 */
export function resolveModelFamilyForShortcut(
  target: string,
  families: ModelFamily[]
): ModelFamily | null {
  const q = target.trim().toLowerCase();
  if (!q || families.length === 0) return null;

  // 1. Exact key or label match
  const exact = families.find(
    (f) => f.key.toLowerCase() === q || f.label.toLowerCase() === q || f.fallbackModelId.toLowerCase() === q
  );
  if (exact) return exact;

  // 2. Word-boundary match in label, key, or fallbackModelId (e.g. "neon" -> "Gemini 4 Neon")
  const escaped = q.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const wordRe = new RegExp(`(^|[^a-z0-9])${escaped}([^a-z0-9]|$)`, 'i');
  const byWord = families.find(
    (f) => wordRe.test(f.label) || wordRe.test(f.key) || wordRe.test(f.fallbackModelId)
  );
  if (byWord) return byWord;

  // 3. Substring fallback
  return (
    families.find(
      (f) =>
        f.label.toLowerCase().includes(q) ||
        f.key.toLowerCase().includes(q) ||
        f.fallbackModelId.toLowerCase().includes(q)
    ) ?? null
  );
}

export function describeShortcutAction(
  action: ShortcutAction,
  families: ModelFamily[] = []
): string {
  if (action.type === 'select-model') {
    const fam = resolveModelFamilyForShortcut(action.model, families);
    if (fam) return fam.label;
    const preset = DEFAULT_MODEL_ALIASES.find((m) => m.value.toLowerCase() === action.model.trim().toLowerCase());
    return preset ? preset.label : action.model;
  }
  const cmd = SHORTCUT_COMMAND_OPTIONS.find((c) => c.id === action.command);
  return cmd ? cmd.label : action.command;
}

const VALID_COMMANDS = new Set<string>(SHORTCUT_COMMAND_OPTIONS.map((c) => c.id));

function isValidAction(raw: unknown): raw is ShortcutAction {
  if (!raw || typeof raw !== 'object') return false;
  const obj = raw as Record<string, unknown>;
  if (obj.type === 'select-model') {
    return typeof obj.model === 'string' && obj.model.trim().length > 0;
  }
  if (obj.type === 'command') {
    return typeof obj.command === 'string' && VALID_COMMANDS.has(obj.command);
  }
  return false;
}

export function sanitizeShortcuts(raw: unknown): ShortcutBinding[] {
  if (!Array.isArray(raw)) return cloneDefaultShortcuts();
  const seenIds = new Set<string>();
  const out: ShortcutBinding[] = [];

  for (const item of raw) {
    if (!item || typeof item !== 'object') continue;
    const obj = item as Record<string, unknown>;
    const id = typeof obj.id === 'string' && obj.id.trim() ? obj.id.trim() : `shortcut-${out.length + 1}`;
    if (seenIds.has(id)) continue;
    const keys = typeof obj.keys === 'string' ? normalizeAccelerator(obj.keys) : '';
    if (!keys || !parseAccelerator(keys)) continue;
    if (!isValidAction(obj.action)) continue;
    const scope: ShortcutScope = obj.scope === 'global' || obj.scope === 'chat'
      ? obj.scope
      : obj.action.type === 'select-model'
        ? 'chat'
        : 'global';
    const enabled = typeof obj.enabled === 'boolean' ? obj.enabled : true;

    seenIds.add(id);
    out.push({
      id,
      keys,
      scope,
      action:
        obj.action.type === 'select-model'
          ? { type: 'select-model', model: obj.action.model.trim() }
          : { type: 'command', command: obj.action.command },
      enabled
    });
  }
  return out;
}

export function loadShortcuts(storage: Pick<Storage, 'getItem'> | null | undefined): ShortcutBinding[] {
  if (!storage) return cloneDefaultShortcuts();
  try {
    const raw = storage.getItem(SHORTCUTS_STORAGE_KEY);
    if (!raw) return cloneDefaultShortcuts();
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) return sanitizeShortcuts(parsed);
    if (parsed && typeof parsed === 'object' && Array.isArray((parsed as { bindings?: unknown }).bindings)) {
      return sanitizeShortcuts((parsed as { bindings: unknown }).bindings);
    }
    return cloneDefaultShortcuts();
  } catch {
    return cloneDefaultShortcuts();
  }
}

export function saveShortcuts(
  storage: Pick<Storage, 'setItem'> | null | undefined,
  bindings: ShortcutBinding[]
): void {
  if (!storage) return;
  try {
    storage.setItem(SHORTCUTS_STORAGE_KEY, JSON.stringify({ version: 1, bindings }));
  } catch {
    // ignore quota / privacy errors
  }
}

export function findShortcutConflict(
  keys: string,
  scope: ShortcutScope,
  bindings: ShortcutBinding[],
  excludeId?: string
): { kind: 'custom'; binding: ShortcutBinding } | { kind: 'builtin'; builtin: BuiltinShortcutInfo } | null {
  const norm = normalizeAccelerator(keys).toLowerCase();
  for (const b of bindings) {
    if (excludeId && b.id === excludeId) continue;
    if (!b.enabled) continue;
    if (normalizeAccelerator(b.keys).toLowerCase() !== norm) continue;
    // Two global shortcuts or any global + chat shortcut overlap; two chat shortcuts overlap.
    if (b.scope === scope || b.scope === 'global' || scope === 'global') {
      return { kind: 'custom', binding: b };
    }
  }
  const builtin = BUILTIN_SHORTCUTS.find((b) => normalizeAccelerator(b.keys).toLowerCase() === norm);
  if (builtin) return { kind: 'builtin', builtin };
  return null;
}

/**
 * Finds the first enabled chat shortcut that selects the given ModelFamily.
 */
export function findShortcutForModelFamily(
  fam: ModelFamily,
  families: ModelFamily[],
  bindings: ShortcutBinding[]
): ShortcutBinding | null {
  for (const b of bindings) {
    if (!b.enabled || b.action.type !== 'select-model') continue;
    const resolved = resolveModelFamilyForShortcut(b.action.model, families);
    if (resolved && resolved.key === fam.key && resolved.agentId === fam.agentId) {
      return b;
    }
  }
  return null;
}
