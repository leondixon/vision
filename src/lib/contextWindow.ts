import type { ChatMessage, ContextWindowUsage } from './types';

export type ContextWindowSeverity = 'normal' | 'warning' | 'critical';
export type ContextWindowSource = 'acp' | 'claude_cli' | 'estimated' | 'idle';

export interface ContextTurnBreakdown {
  inputTokens: number | null;
  outputTokens: number | null;
  cachedReadTokens: number | null;
  cachedWriteTokens: number | null;
  thoughtTokens: number | null;
}

export interface ResolvedContextWindow {
  used: number;
  size: number;
  remaining: number;
  pct: number;
  ringPct: number;
  compactPctLabel: string;
  exactPctLabel: string;
  formattedUsed: string;
  formattedSize: string;
  formattedRemaining: string;
  severity: ContextWindowSeverity;
  source: ContextWindowSource;
  isEstimated: boolean;
  turnBreakdown: ContextTurnBreakdown | null;
  summaryText: string;
}

export function inferModelContextWindow(modelId: string, agentId = 'agy'): number {
  const lower = (modelId || '').trim().toLowerCase();
  const agent = (agentId || 'agy').trim().toLowerCase();

  if (
    lower.includes('gemini') ||
    lower.includes('neon') ||
    lower.includes('carbon') ||
    lower.includes('helium') ||
    lower.includes('hydrogen') ||
    lower.includes('argon')
  ) {
    return 1_048_576;
  }

  if (lower.includes('opus-5') || lower.includes('opus 5') || lower.includes('1m')) {
    return 1_000_000;
  }

  if (
    lower.includes('claude') ||
    lower.includes('fable') ||
    lower.includes('opus') ||
    lower.includes('sonnet') ||
    lower.includes('haiku')
  ) {
    // Antigravity-hosted Claude models run with 1M context unless otherwise reported;
    // standalone Claude CLI defaults to 200k until reported live.
    return agent === 'agy' ? 1_000_000 : 200_000;
  }

  if (lower.includes('gpt-5') || lower.includes('codex')) {
    return 400_000;
  }

  return 200_000;
}

export function formatTokenCount(tokens: number): string {
  const n = Math.max(0, Math.round(Number.isFinite(tokens) ? tokens : 0));
  if (n >= 1_000_000) {
    // Treat 1,048,576 (2^20) as clean "1M" like standard LLM context badges.
    if (n === 1_048_576 || n === 1_000_000) return '1M';
    if (n === 2_097_152 || n === 2_000_000) return '2M';
    const millions = n / 1_000_000;
    const rounded = millions >= 10 ? Math.round(millions).toString() : millions.toFixed(1).replace(/\.0$/, '');
    return `${rounded}M`;
  }
  if (n >= 1_000) {
    const thousands = n / 1_000;
    if (thousands >= 100) return `${Math.round(thousands)}k`;
    return `${thousands.toFixed(1).replace(/\.0$/, '')}k`;
  }
  return n.toLocaleString('en-US');
}

export function formatExactTokenCount(tokens: number): string {
  const n = Math.max(0, Math.round(Number.isFinite(tokens) ? tokens : 0));
  return n.toLocaleString('en-US');
}

export function estimateTokensFromMessages(
  messages: ChatMessage[],
  streamingContent = '',
  streamingThoughts: string[] = []
): number {
  let chars = 0;
  for (const msg of messages) {
    chars += (msg.content || '').length;
    if (Array.isArray(msg.thoughts)) {
      for (const t of msg.thoughts) chars += (t || '').length;
    }
    if (Array.isArray(msg.context_items)) {
      for (const ctx of msg.context_items) {
        chars += (ctx.title || '').length + (ctx.snippet || '').length;
      }
    }
    if (Array.isArray(msg.tool_calls)) {
      for (const tc of msg.tool_calls) {
        chars += (tc.title || '').length;
        if (tc.diff) chars += tc.diff.length;
      }
    }
  }
  chars += (streamingContent || '').length;
  for (const t of streamingThoughts) {
    chars += (t || '').length;
  }
  if (chars <= 0) return 0;
  return Math.max(1, Math.round(chars / 4));
}

function normalizeNullableCount(val: number | null | undefined): number | null {
  if (typeof val !== 'number' || !Number.isFinite(val) || val < 0) return null;
  return Math.round(val);
}

function extractTurnBreakdown(usage: ContextWindowUsage | null | undefined): ContextTurnBreakdown | null {
  if (!usage) return null;
  const inputTokens = normalizeNullableCount(usage.input_tokens);
  const outputTokens = normalizeNullableCount(usage.output_tokens);
  const cachedReadTokens = normalizeNullableCount(usage.cached_read_tokens);
  const cachedWriteTokens = normalizeNullableCount(usage.cached_write_tokens);
  const thoughtTokens = normalizeNullableCount(usage.thought_tokens);

  if (
    inputTokens === null &&
    outputTokens === null &&
    cachedReadTokens === null &&
    cachedWriteTokens === null &&
    thoughtTokens === null
  ) {
    return null;
  }

  return {
    inputTokens,
    outputTokens,
    cachedReadTokens,
    cachedWriteTokens,
    thoughtTokens
  };
}

export function resolveContextWindow(params: {
  usage: ContextWindowUsage | null | undefined;
  modelId: string;
  agentId: string;
  messages: ChatMessage[];
  streamingContent?: string;
  streamingThoughts?: string[];
}): ResolvedContextWindow {
  const inferredSize = inferModelContextWindow(params.modelId, params.agentId);
  const rawUsage = params.usage ?? null;

  let used = 0;
  let size = inferredSize;
  let source: ContextWindowSource = 'idle';
  let turnBreakdown: ContextTurnBreakdown | null = null;

  if (rawUsage && Number.isFinite(rawUsage.size) && rawUsage.size > 0) {
    used = Math.max(0, Math.round(rawUsage.used));
    size = Math.max(1, Math.round(rawUsage.size));
    source =
      rawUsage.source === 'claude_cli'
        ? 'claude_cli'
        : rawUsage.source === 'estimated'
          ? 'estimated'
          : 'acp';
    turnBreakdown = extractTurnBreakdown(rawUsage);
  } else {
    const estimated = estimateTokensFromMessages(
      params.messages,
      params.streamingContent ?? '',
      params.streamingThoughts ?? []
    );
    if (estimated > 0) {
      used = estimated;
      size = inferredSize;
      source = 'estimated';
    }
  }

  const remaining = Math.max(0, size - used);
  const pct = size > 0 ? Math.max(0, Math.min(100, (used / size) * 100)) : 0;
  const ringPct = pct <= 0 ? 0 : Math.min(100, Math.max(3, pct));

  const compactPctLabel =
    used <= 0 ? '0%' : pct < 1 ? '<1%' : `${Math.round(pct)}%`;
  const exactPctLabel =
    used <= 0
      ? '0%'
      : pct < 0.1
        ? '<0.1%'
        : pct < 10
          ? `${pct.toFixed(1)}%`
          : `${Math.round(pct)}%`;

  const severity: ContextWindowSeverity =
    pct >= 90 ? 'critical' : pct >= 75 ? 'warning' : 'normal';

  const formattedUsed = formatTokenCount(used);
  const formattedSize = formatTokenCount(size);
  const formattedRemaining = formatTokenCount(remaining);
  const isEstimated = source === 'estimated';

  const prefix = isEstimated ? 'Context window (estimated)' : 'Context window';
  const summaryText = `${prefix}: ${formattedUsed} / ${formattedSize} tokens (${exactPctLabel}) — Click for details`;

  return {
    used,
    size,
    remaining,
    pct,
    ringPct,
    compactPctLabel,
    exactPctLabel,
    formattedUsed,
    formattedSize,
    formattedRemaining,
    severity,
    source,
    isEstimated,
    turnBreakdown,
    summaryText
  };
}
