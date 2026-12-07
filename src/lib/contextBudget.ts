export type ContextHealth = 'ok' | 'warn' | 'high';

export interface EstimateActiveContextOptions {
  basePromptTokens?: number;
  maxTurns?: number;
  maxOlderChars?: number;
}

export const CONTEXT_THRESHOLD_WARN = 80_000;
export const CONTEXT_THRESHOLD_HIGH = 150_000;
export const CONTEXT_BUDGET_TOOLTIP =
  '<80k sweet spot · 80k–150k compact soon · >150k reset recommended';

/**
 * Estimates active prompt context tokens mirroring the backend history window:
 * takes the last `maxTurns` non-empty messages, keeps the latest message at full
 * length, caps earlier messages to `maxOlderChars`, and adds `basePromptTokens`.
 */
export function estimateActiveContextTokens(
  messages: ReadonlyArray<{ content: string }>,
  opts?: EstimateActiveContextOptions
): number {
  const basePromptTokens = opts?.basePromptTokens ?? 2500;
  const maxTurns = opts?.maxTurns ?? 24;
  const maxOlderChars = opts?.maxOlderChars ?? 6000;

  const nonEmpty: string[] = [];
  for (const msg of messages) {
    const trimmed = msg?.content?.trim();
    if (trimmed) {
      nonEmpty.push(trimmed);
    }
  }

  const window = maxTurns > 0 ? nonEmpty.slice(-maxTurns) : [];
  let totalChars = 0;
  const lastIdx = window.length - 1;
  for (let i = 0; i < window.length; i++) {
    const len = window[i].length;
    totalChars += i === lastIdx ? len : Math.min(len, maxOlderChars);
  }

  return Math.round(totalChars / 4) + basePromptTokens;
}

export function formatCompactTokens(tokens: number): string {
  const safe = Math.max(0, Math.round(tokens));
  if (safe < 1000) return '<1k';
  const k = Math.round(safe / 1000);
  if (k < 1) return '<1k';
  return `~${k}k`;
}

export function getContextHealth(tokens: number): ContextHealth {
  if (tokens >= CONTEXT_THRESHOLD_HIGH) return 'high';
  if (tokens >= CONTEXT_THRESHOLD_WARN) return 'warn';
  return 'ok';
}
