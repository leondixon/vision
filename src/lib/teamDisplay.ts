import type { AgentStatusView } from './types';
import type { TeamActionCard, TeamPersona } from './teamTypes';

export function personaRuntimeLabel(persona: TeamPersona, agents: AgentStatusView[]): string {
  if (persona.runtime === 'cursor') return 'Cursor (Grok)';
  if (persona.runtime === 'acp') {
    if (!persona.agentId) return 'Agent';
    return agents.find((a) => a.id === persona.agentId)?.name ?? persona.agentId;
  }
  return 'LLM';
}

export function personaRuntimeDescription(persona: TeamPersona, agents: AgentStatusView[]): string {
  if (persona.runtime === 'cursor') return 'Cursor CLI runtime (Grok model)';
  if (persona.runtime === 'acp') return `ACP agent: ${personaRuntimeLabel(persona, agents)}`;
  return 'LLM (Cloud Brain)';
}

export type PersonaHealth = 'running' | 'error' | 'online' | 'idle' | 'off';

export function personaHealth(persona: TeamPersona, running: boolean): PersonaHealth {
  if (running) return 'running';
  if (persona.lastError) return 'error';
  if (!persona.enabled) return 'off';
  return persona.status === 'idle' ? 'idle' : 'online';
}

export const PERSONA_HEALTH_LABELS: Record<PersonaHealth, string> = {
  running: 'Running',
  error: 'Last run failed',
  online: 'Online',
  idle: 'Idle',
  off: 'Disabled'
};

export function defaultCardActionLabel(card: TeamActionCard): string {
  switch (card.actionType) {
    case 'open_chat':
      return 'Open Chat';
    case 'open_url':
      return 'Open';
    case 'confirm':
      return 'Approve';
    case 'start_chat':
      return 'Start Chat';
  }
}

export function cardActionLabel(card: TeamActionCard): string {
  return card.actionLabel?.trim() || defaultCardActionLabel(card);
}

export function urlHost(raw: string | null | undefined): string | null {
  if (!raw) return null;
  try {
    const url = new URL(raw);
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null;
    return url.host || null;
  } catch {
    return null;
  }
}

/** `/Users/me/Library/…/team/workspaces/pm` → `~/Library/…/team/workspaces/pm` for display only. */
export function shortenHomePath(path: string): string {
  return path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~');
}

/** `30` → `30m`, `120` → `2h`, `0` → `` (manual only). */
export function formatScheduleInterval(minutes: number): string {
  if (!minutes || minutes <= 0) return '';
  if (minutes < 60 || minutes % 60 !== 0) return `${minutes}m`;
  return `${minutes / 60}h`;
}

/** `30_000` → `just now`, `4 * 60_000` → `4m`, longer spans in h/d. Empty for unparsable input. */
export function formatAge(ms: number): string {
  if (!Number.isFinite(ms)) return '';
  const secs = Math.max(0, ms / 1000);
  if (secs < 45) return 'just now';
  if (secs < 3600) return `${Math.max(1, Math.round(secs / 60))}m`;
  if (secs < 86_400) return `${Math.floor(secs / 3600)}h`;
  return `${Math.floor(secs / 86_400)}d`;
}

export function formatAgo(iso: string | null | undefined, nowMs: number): string {
  const t = iso ? Date.parse(iso) : NaN;
  if (Number.isNaN(t)) return '';
  const age = formatAge(nowMs - t);
  return age === 'just now' ? age : `${age} ago`;
}

/** "Every 30m · ran 4m ago · next ~26m" (or "Manual runs only · never run"). */
export function personaScheduleLine(
  persona: Pick<TeamPersona, 'scheduleMinutes' | 'lastRunAt' | 'enabled'>,
  nowMs: number
): string {
  const interval = formatScheduleInterval(persona.scheduleMinutes);
  const parts = [interval ? `Every ${interval}` : 'Manual runs only'];
  const lastMs = persona.lastRunAt ? Date.parse(persona.lastRunAt) : NaN;
  parts.push(Number.isNaN(lastMs) ? 'never run' : `ran ${formatAgo(persona.lastRunAt, nowMs)}`);
  if (interval && persona.enabled) {
    if (Number.isNaN(lastMs)) {
      parts.push('next run soon');
    } else {
      const dueMs = lastMs + persona.scheduleMinutes * 60_000 - nowMs;
      parts.push(dueMs <= 30_000 ? 'next run due' : `next ~${formatAge(dueMs)}`);
    }
  }
  return parts.join(' · ');
}

function localDayKey(d: Date): string {
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

/** Stable per-local-day key for grouping messages; empty for unparsable timestamps. */
export function messageDayKey(iso: string | null | undefined): string {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? '' : localDayKey(new Date(t));
}

/** "Today", "Yesterday", "Mon, 14 Dec" or "14 Dec 2025" for other years. */
export function formatDayLabel(iso: string, nowMs: number): string {
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return '';
  const d = new Date(t);
  const now = new Date(nowMs);
  if (localDayKey(d) === localDayKey(now)) return 'Today';
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (localDayKey(d) === localDayKey(yesterday)) return 'Yesterday';
  return d.toLocaleDateString(undefined, {
    weekday: d.getFullYear() === now.getFullYear() ? 'short' : undefined,
    day: 'numeric',
    month: 'short',
    year: d.getFullYear() === now.getFullYear() ? undefined : 'numeric'
  });
}
