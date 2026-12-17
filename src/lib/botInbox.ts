import type { TeamPersona } from './teamTypes';
import type { Chat, ServerWsEvent, UiCommand, UiStateSnapshot } from './types';
import type { ContextDrawerTab } from './uiState';

const TEAM_PREFIX = 'team:';

export function isInboxPending(chat: Pick<Chat, 'inbox_state' | 'archived'>): boolean {
  return chat.inbox_state === 'pending' && !chat.archived;
}

export interface InboxBot {
  name: string;
  persona: TeamPersona | null;
}

/** `created_by` is a session chat_id like "team:pm"; anything else non-empty is an unnamed bot. */
export function resolveInboxBot(
  createdBy: string | null | undefined,
  personas: readonly TeamPersona[]
): InboxBot | null {
  const raw = createdBy?.trim();
  if (!raw) return null;
  if (!raw.startsWith(TEAM_PREFIX)) return { name: 'Bot', persona: null };
  const personaId = raw.slice(TEAM_PREFIX.length);
  const persona = personas.find((p) => p.id === personaId) ?? null;
  return { name: persona?.name || 'Bot', persona };
}

/** The backend may send the command flat (`command`) or wrapped in `payload`. */
export function extractUiCommand(event: Extract<ServerWsEvent, { type: 'ui_command' }>): UiCommand | null {
  const candidate =
    event.command ??
    (event.payload && 'command' in event.payload ? event.payload.command : event.payload);
  if (!candidate || typeof candidate !== 'object') return null;
  const action = (candidate as UiCommand).action;
  if (typeof action !== 'string' || !action.trim()) return null;
  return candidate as UiCommand;
}

const DRAWER_TABS: readonly ContextDrawerTab[] = [
  'home',
  'linear',
  'slack',
  'diff',
  'swarm',
  'sidechat',
  'docs',
  'terminal',
  'browser'
];

const DRAWER_ALIASES: Record<string, ContextDrawerTab> = {
  clank: 'swarm',
  side: 'sidechat',
  'side-chat': 'sidechat',
  changes: 'diff',
  files: 'docs'
};

export type DrawerRequest = { kind: 'open'; tab: ContextDrawerTab } | { kind: 'close' } | null;

export function parseDrawerRequest(drawer: string | null | undefined): DrawerRequest {
  const value = drawer?.trim().toLowerCase();
  if (!value) return null;
  if (value === 'none' || value === 'close' || value === 'closed' || value === 'off') {
    return { kind: 'close' };
  }
  const tab = (DRAWER_TABS as readonly string[]).includes(value)
    ? (value as ContextDrawerTab)
    : DRAWER_ALIASES[value];
  return tab ? { kind: 'open', tab } : null;
}

export function toastVariantForTone(
  tone: string | null | undefined
): 'info' | 'success' | 'error' {
  const value = tone?.trim().toLowerCase();
  if (value === 'success' || value === 'ok') return 'success';
  if (value === 'error' || value === 'danger' || value === 'warning') return 'error';
  return 'info';
}

export function uiSnapshotKey(snapshot: UiStateSnapshot): string {
  return [
    snapshot.workspace_view,
    snapshot.sidebar_tab,
    snapshot.active_chat_id,
    snapshot.split_chat_id,
    snapshot.active_drawer,
    snapshot.active_clank_id
  ]
    .map((v) => v ?? '')
    .join('|');
}
