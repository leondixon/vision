import type { AgentStatusView } from './types';
import type { TeamActionCard, TeamEventSubscription, TeamPersona, TeamTurnRoute } from './teamTypes';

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

const ROUTE_INTENT_LABELS: Record<string, string> = {
  quick_chat: 'Fast',
  tool_action: 'Tools',
  deep_reasoning: 'Deep',
  delegate_work: 'Delegate',
  pinned: 'Pinned'
};

/** `quick_chat` → `Fast`; unknown intents become title-cased words (`code_review` → `Code review`). */
export function routeIntentLabel(intent: string): string {
  const known = ROUTE_INTENT_LABELS[intent];
  if (known) return known;
  const words = intent.replace(/[_-]+/g, ' ').trim();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : 'Routed';
}

const MODEL_TIER_NAMES = ['fable', 'opus', 'sonnet', 'haiku', 'carbon', 'neon', 'helium', 'hydrogen', 'argon', 'grok'];

/** `claude-opus-5-5` → `Opus`, `hydrogen` → `Hydrogen`; unrecognised ids are shown verbatim. */
export function shortModelName(model: string): string {
  const lower = model.toLowerCase();
  const tier = MODEL_TIER_NAMES.find((t) => new RegExp(`(^|[^a-z])${t}([^a-z]|$)`).test(lower));
  return tier ? tier.charAt(0).toUpperCase() + tier.slice(1) : model;
}

/** `Fast · Hydrogen`, `Deep · Opus`; falls back to the agent id, then the bare intent. */
export function formatRouteLabel(route: TeamTurnRoute): string {
  const intent = routeIntentLabel(route.intent);
  const target = route.model ? shortModelName(route.model) : route.agentId;
  return target ? `${intent} · ${target}` : intent;
}

/** Tooltip text: the router's reason plus the exact agent/model it chose. */
export function routeTooltip(route: TeamTurnRoute): string {
  const target = [route.agentId, route.model].filter(Boolean).join(' / ');
  return [route.reason.trim(), target ? `Ran on ${target}` : ''].filter(Boolean).join(' — ');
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

export const EVENT_SUBSCRIPTION_LABELS: Record<TeamEventSubscription, string> = {
  'linear.issue': 'Linear issues',
  'chat.completed': 'Coding chat completed',
  'grok_bot.reply': 'Grok Bot reply'
};

const CRON_FIELDS = [
  { name: 'minute', min: 0, max: 59 },
  { name: 'hour', min: 0, max: 23 },
  { name: 'day of month', min: 1, max: 31 },
  { name: 'month', min: 1, max: 12 },
  // 0 and 7 are both Sunday.
  { name: 'day of week', min: 0, max: 7 }
] as const;

function cronFieldError(part: string, field: (typeof CRON_FIELDS)[number]): string | null {
  const bad = `Invalid ${field.name} "${part}" (allowed ${field.min}-${field.max})`;
  const [range, step, ...extra] = part.split('/');
  if (extra.length > 0 || range === '') return bad;
  if (step !== undefined && !/^[1-9]\d*$/.test(step)) return bad;
  if (range === '*') return null;
  const bounds = range.split('-');
  if (bounds.length > 2 || bounds.some((b) => !/^\d+$/.test(b))) return bad;
  // Matches the backend: a step needs '*' or an 'a-b' range, so '5/2' is rejected.
  if (step !== undefined && bounds.length !== 2) return bad;
  const nums = bounds.map(Number);
  if (nums.some((n) => n < field.min || n > field.max)) return bad;
  if (nums.length === 2 && nums[0] > nums[1]) return bad;
  return null;
}

/** Validates a standard 5-field cron expression; returns a user-facing error or null. */
export function validateCronExpr(expr: string): string | null {
  const fields = expr.trim().split(/\s+/).filter(Boolean);
  if (fields.length !== 5) {
    return 'Use 5 fields: minute hour day-of-month month day-of-week';
  }
  for (let i = 0; i < fields.length; i += 1) {
    for (const part of fields[i].split(',')) {
      const err = cronFieldError(part, CRON_FIELDS[i]);
      if (err) return err;
    }
  }
  return null;
}

const WEEKDAY_NAMES = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

/** Short label for common cron shapes, e.g. "Weekdays 09:00 UTC"; falls back to the raw expression. */
export function describeCron(expr: string): string {
  const trimmed = expr.trim().replace(/\s+/g, ' ');
  const fields = trimmed.split(' ');
  if (fields.length !== 5) return trimmed;
  const [min, hour, dom, mon, dow] = fields;
  const everyMin = /^\*\/([1-9]\d*)$/.exec(min);
  if (everyMin && hour === '*' && dom === '*' && mon === '*' && dow === '*') {
    return `Every ${formatScheduleInterval(Number(everyMin[1]))}`;
  }
  if (/^\d+$/.test(min) && hour === '*' && dom === '*' && mon === '*' && dow === '*') {
    return `Hourly at :${min.padStart(2, '0')}`;
  }
  if (!/^\d+$/.test(min) || !/^\d+$/.test(hour) || dom !== '*' || mon !== '*') {
    return `Cron ${trimmed}`;
  }
  const at = `${hour.padStart(2, '0')}:${min.padStart(2, '0')} UTC`;
  if (dow === '*') return `Daily ${at}`;
  if (dow === '1-5') return `Weekdays ${at}`;
  if (dow === '0,6' || dow === '6,0') return `Weekends ${at}`;
  if (/^[0-7]$/.test(dow)) return `${WEEKDAY_NAMES[Number(dow)]} ${at}`;
  return `Cron ${trimmed}`;
}

/** Compact schedule label: cron description, "Every 30m", or "Manual". */
export function personaScheduleLabel(persona: Pick<TeamPersona, 'scheduleMinutes' | 'cronExpr'>): string {
  if (persona.cronExpr) return describeCron(persona.cronExpr);
  const interval = formatScheduleInterval(persona.scheduleMinutes);
  return interval ? `Every ${interval}` : 'Manual';
}

/** "Every 30m · ran 4m ago · next ~26m" (or "Manual runs only · never run"). */
export function personaScheduleLine(
  persona: Pick<TeamPersona, 'scheduleMinutes' | 'cronExpr' | 'lastRunAt' | 'enabled'>,
  nowMs: number
): string {
  const interval = persona.cronExpr ? '' : formatScheduleInterval(persona.scheduleMinutes);
  const lead = persona.cronExpr ? describeCron(persona.cronExpr) : interval ? `Every ${interval}` : 'Manual runs only';
  const parts = [lead];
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
