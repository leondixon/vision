import type { BadgeTone } from '../ui';
import type { TeamTrigger } from '../../teamTypes';

export const TRIGGER_STATUS_LABELS: Record<TeamTrigger['status'], string> = {
  queued: 'queued',
  running: 'running',
  done: 'done',
  failed: 'failed'
};

export const TRIGGER_STATUS_TONES: Record<TeamTrigger['status'], BadgeTone> = {
  queued: 'warning',
  running: 'accent',
  done: 'success',
  failed: 'danger'
};

export function runTimestamp(t: TeamTrigger): string {
  return t.finishedAt ?? t.startedAt ?? t.createdAt;
}

export function absoluteTime(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? '' : d.toLocaleString();
}

export function triggerSummary(t: TeamTrigger): string {
  const event = t.event.length > 90 ? `${t.event.slice(0, 89)}…` : t.event;
  return `${t.source} · ${event}`;
}

export function errorMessage(err: unknown, fallback: string): string {
  return err instanceof Error && err.message ? err.message : fallback;
}
