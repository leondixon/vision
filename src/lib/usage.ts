import type { AntigravityQuotaBucket, AntigravityQuotaGroup } from './types';

export function findQuotaBucket(
  group: AntigravityQuotaGroup,
  win: '5h' | 'weekly'
): AntigravityQuotaBucket | undefined {
  return group.buckets.find((b) => b.window.toLowerCase() === win);
}

export function shortQuotaGroupName(name: string): string {
  const lower = name.toLowerCase();
  if (lower.includes('gemini')) return 'Gemini';
  if (lower.includes('claude')) return 'Claude/GPT';
  return name.replace(/\s+models$/i, '').trim() || name;
}

export function formatQuotaPct(pct: number): string {
  return `${Math.round(Math.max(0, Math.min(100, pct)))}%`;
}

export function quotaFillColor(remainingPct: number): string {
  if (remainingPct <= 15) return '#f87171';
  if (remainingPct <= 35) return '#fbbf24';
  return '#4d9bff';
}

export function formatResetCountdown(iso: string | null | undefined): string | null {
  if (!iso || iso.startsWith('1970-01-01')) return null;
  const target = Date.parse(iso);
  if (!Number.isFinite(target)) return null;
  const diffMs = target - Date.now();
  if (diffMs <= 0) return 'soon';
  const totalMins = Math.floor(diffMs / 60_000);
  const days = Math.floor(totalMins / (60 * 24));
  const hours = Math.floor((totalMins % (60 * 24)) / 60);
  const mins = totalMins % 60;
  if (days > 0) return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
  if (hours > 0) return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
  return `${Math.max(1, mins)}m`;
}
