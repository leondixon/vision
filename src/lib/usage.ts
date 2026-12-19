import { formatModelLabel } from './models';
import type {
  AntigravityQuotaBucket,
  AntigravityQuotaGroup,
  AntigravityUsageResponse,
  IntegrationsModelsResponse
} from './types';

export type UsageSectionBrand = 'gemini' | 'claude' | 'default';

export interface UsageBucketSubgroup {
  label: string | null;
  buckets: AntigravityQuotaBucket[];
}

export interface UsageSection {
  id: 'gemini' | 'claude' | string;
  name: string;
  brand: UsageSectionBrand;
  subgroups: UsageBucketSubgroup[];
  emptyMessage: string | null;
  error: string | null;
  fetchedAt: string | null;
}

export interface ResolvedModelUsage {
  supported: boolean;
  available: boolean;
  activeGroup: AntigravityQuotaGroup | null;
  otherGroups: AntigravityQuotaGroup[];
  sections: UsageSection[];
  weeklyBucket: AntigravityQuotaBucket | null;
  fiveHourBucket: AntigravityQuotaBucket | null;
  orderedBuckets: AntigravityQuotaBucket[];
  primaryRingPct: number;
  secondaryRingPct: number | null;
  summaryText: string;
  error: string | null;
  fetchedAt: string | null;
}

export function isWeeklyBucket(bucket: AntigravityQuotaBucket): boolean {
  const win = (bucket.window || '').trim().toLowerCase();
  if (win === 'model_weekly') return false;
  if (win === 'weekly' || win === 'week') return true;
  return /week/i.test(bucket.id || '') || /week/i.test(bucket.name || '');
}

export function isFiveHourBucket(bucket: AntigravityQuotaBucket): boolean {
  const win = (bucket.window || '').trim().toLowerCase();
  if (win === '5h') return true;
  return (
    /5h|five[\s-]?hour/i.test(bucket.id || '') ||
    /5h|five[\s-]?hour/i.test(bucket.name || '')
  );
}

export function isClaudeQuotaGroup(group: AntigravityQuotaGroup | null | undefined): boolean {
  if (!group) return false;
  return (
    /claude|gpt|3p/i.test(group.name || '') ||
    group.buckets.some((b) => /claude|gpt|3p/i.test(b.id || ''))
  );
}

export function isGeminiQuotaGroup(group: AntigravityQuotaGroup | null | undefined): boolean {
  if (!group) return false;
  return (
    /gemini/i.test(group.name || '') ||
    group.buckets.some((b) => /gemini/i.test(b.id || ''))
  );
}

export function formatGroupDisplayName(group: AntigravityQuotaGroup | null | undefined): string {
  if (!group) return 'Usage';
  if (isClaudeQuotaGroup(group)) return 'Claude';
  const trimmed = (group.name || '').trim();
  if (/^gemini\b/i.test(trimmed)) return 'Gemini';
  const stripped = trimmed.replace(/\s+models?$/i, '').trim();
  return stripped || trimmed || 'Usage';
}

export function formatBucketWindowLabel(bucket: AntigravityQuotaBucket): string {
  if (isWeeklyBucket(bucket)) return 'Weekly limit';
  if (isFiveHourBucket(bucket)) return '5-hour limit';
  const cleaned = (bucket.name || '')
    .replace(/\s*remaining\s*$/i, '')
    .trim();
  if (cleaned) return cleaned;
  const win = (bucket.window || '').trim();
  return win || 'Usage limit';
}

export function formatBucketShortName(bucket: AntigravityQuotaBucket): string {
  if (isWeeklyBucket(bucket)) return 'Weekly';
  if (isFiveHourBucket(bucket)) return '5-hour';
  return formatBucketWindowLabel(bucket);
}

export function formatCompactResetCountdown(
  resetTime: string | null | undefined,
  nowMs = Date.now()
): string | null {
  if (!resetTime || !resetTime.trim()) return null;
  const targetMs = Date.parse(resetTime);
  if (!Number.isFinite(targetMs)) return null;
  const diffMs = targetMs - nowMs;
  if (diffMs <= 0) return 'soon';
  if (diffMs < 60_000) return '<1m';

  const totalMinutes = Math.round(diffMs / 60_000);
  const days = Math.floor(totalMinutes / (60 * 24));
  const hours = Math.floor((totalMinutes % (60 * 24)) / 60);
  const minutes = totalMinutes % 60;

  if (days > 0) {
    return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
  }
  if (hours > 0) {
    return minutes > 0 ? `${hours}h ${minutes}m` : `${hours}h`;
  }
  return `${minutes}m`;
}

export function formatResetCountdown(
  resetTime: string | null | undefined,
  nowMs = Date.now()
): string | null {
  const compact = formatCompactResetCountdown(resetTime, nowMs);
  if (!compact) return null;
  return compact === 'soon' ? 'Resets soon' : `Resets in ${compact}`;
}

export function formatRelativeUpdated(
  fetchedAt: string | null | undefined,
  nowMs = Date.now()
): string | null {
  if (!fetchedAt || !fetchedAt.trim()) return null;
  const ts = Date.parse(fetchedAt);
  if (!Number.isFinite(ts)) return null;
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 60) return 'Updated just now';
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `Updated ${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `Updated ${diffHr}h ago`;
  const diffDays = Math.floor(diffHr / 24);
  return `Updated ${diffDays}d ago`;
}

export function findUsageGroupForModel(
  modelId: string,
  providerModels: IntegrationsModelsResponse | null,
  groups: AntigravityQuotaGroup[]
): AntigravityQuotaGroup | null {
  if (!groups || groups.length === 0) return null;

  const baseLabel = formatModelLabel(modelId, providerModels).trim().toLowerCase();
  const rawId = (modelId || '').trim().toLowerCase();

  // Pass 1: exact model family name match inside group description
  // (e.g. "Models within this group: Gemini 4 Neon, Gemini 4 Carbon, ...")
  if (baseLabel) {
    const byDescription = groups.find((g) =>
      (g.description || '').toLowerCase().includes(baseLabel)
    );
    if (byDescription) return byDescription;
  }

  // Pass 2: keyword / provider family fallback
  const combined = `${baseLabel} ${rawId}`;
  if (/gemini|neon|carbon|helium|hydrogen|argon/i.test(combined)) {
    const geminiGroup = groups.find(
      (g) =>
        /gemini/i.test(g.name) ||
        g.buckets.some((b) => /gemini/i.test(b.id))
    );
    if (geminiGroup) return geminiGroup;
  }

  if (/claude|fable|opus|sonnet|haiku|gpt|openai|\bo[134]\b/i.test(combined)) {
    const thirdPartyGroup = groups.find(
      (g) =>
        /claude|gpt|3p/i.test(g.name) ||
        g.buckets.some((b) => /claude|gpt|3p/i.test(b.id))
    );
    if (thirdPartyGroup) return thirdPartyGroup;
  }

  // Pass 3: fallback to first group
  return groups[0];
}

function clampUsedPct(raw: number | undefined): number {
  if (typeof raw !== 'number' || !Number.isFinite(raw)) return 0;
  return Math.max(0, Math.min(100, Math.round(raw)));
}

export function orderGroupBuckets(buckets: AntigravityQuotaBucket[]): AntigravityQuotaBucket[] {
  const rank = (b: AntigravityQuotaBucket): number => {
    if (isWeeklyBucket(b)) return 0;
    if (isFiveHourBucket(b)) return 1;
    return 2;
  };
  return [...buckets].sort((a, b) => rank(a) - rank(b));
}

function formatAntigravitySubgroupLabel(group: AntigravityQuotaGroup): string {
  if (isClaudeQuotaGroup(group)) return 'Other models';
  const trimmed = (group.name || '').trim();
  return trimmed || 'Other models';
}

export function buildAntigravityUsageSection(
  usage: AntigravityUsageResponse | null
): UsageSection {
  const groups = usage?.groups ?? [];
  const available = Boolean(usage?.available && groups.length > 0);
  if (!available) {
    return {
      id: 'gemini',
      name: 'Gemini',
      brand: 'gemini',
      subgroups: [],
      emptyMessage: usage?.description ?? 'Usage data is currently unavailable.',
      error: usage?.error ?? null,
      fetchedAt: usage?.fetched_at ?? null
    };
  }

  const geminiGroups = groups.filter((g) => isGeminiQuotaGroup(g));
  const nonGeminiGroups = groups.filter((g) => !isGeminiQuotaGroup(g));
  const subgroups: UsageBucketSubgroup[] = [];

  if (geminiGroups.length > 0) {
    const geminiBuckets = orderGroupBuckets(geminiGroups.flatMap((g) => g.buckets));
    if (geminiBuckets.length > 0) {
      subgroups.push({ label: null, buckets: geminiBuckets });
    }
  }

  for (const grp of nonGeminiGroups) {
    const ordered = orderGroupBuckets(grp.buckets);
    if (ordered.length > 0) {
      subgroups.push({
        label: subgroups.length > 0 ? formatAntigravitySubgroupLabel(grp) : null,
        buckets: ordered
      });
    }
  }

  return {
    id: 'gemini',
    name: 'Gemini',
    brand: 'gemini',
    subgroups,
    emptyMessage: subgroups.length === 0 ? 'Usage data is currently unavailable.' : null,
    error: usage?.error ?? null,
    fetchedAt: usage?.fetched_at ?? null
  };
}

export function buildClaudeUsageSection(
  claudeUsage: AntigravityUsageResponse | null | undefined
): UsageSection {
  const groups = claudeUsage?.groups ?? [];
  const available = Boolean(claudeUsage?.available && groups.length > 0);
  if (!available) {
    return {
      id: 'claude',
      name: 'Claude',
      brand: 'claude',
      subgroups: [],
      emptyMessage:
        claudeUsage?.description || 'Send a message with Claude to sync live usage.',
      error: claudeUsage?.error ?? null,
      fetchedAt: claudeUsage?.fetched_at ?? null
    };
  }

  const allBuckets = orderGroupBuckets(groups.flatMap((g) => g.buckets));
  return {
    id: 'claude',
    name: 'Claude',
    brand: 'claude',
    subgroups: allBuckets.length > 0 ? [{ label: null, buckets: allBuckets }] : [],
    emptyMessage:
      allBuckets.length === 0
        ? claudeUsage?.description || 'Send a message with Claude to sync live usage.'
        : null,
    error: claudeUsage?.error ?? null,
    fetchedAt: claudeUsage?.fetched_at ?? null
  };
}

function latestTimestamp(a: string | null | undefined, b: string | null | undefined): string | null {
  const ta = a ? Date.parse(a) : NaN;
  const tb = b ? Date.parse(b) : NaN;
  if (Number.isFinite(ta) && Number.isFinite(tb)) {
    return tb > ta ? b! : a!;
  }
  if (Number.isFinite(ta)) return a!;
  if (Number.isFinite(tb)) return b!;
  return a || b || null;
}

export function resolveModelUsage(params: {
  agentId: string;
  modelId: string;
  providerModels: IntegrationsModelsResponse | null;
  usage: AntigravityUsageResponse | null;
  claudeUsage?: AntigravityUsageResponse | null;
  claudeDetected?: boolean;
  antigravityDetected?: boolean;
}): ResolvedModelUsage {
  const normalizedAgent = (params.agentId || 'agy').trim().toLowerCase();
  const isAgy = normalizedAgent === 'agy';
  const isClaude = normalizedAgent === 'claude' || normalizedAgent === 'claude-cli';
  const supported = isAgy || isClaude;

  if (!supported) {
    return {
      supported: false,
      available: false,
      activeGroup: null,
      otherGroups: [],
      sections: [],
      weeklyBucket: null,
      fiveHourBucket: null,
      orderedBuckets: [],
      primaryRingPct: 0,
      secondaryRingPct: null,
      summaryText: 'Live usage limits unavailable for this subscription — Click for details',
      error: null,
      fetchedAt: null
    };
  }

  const agyUsage = params.usage;
  const claudeUsage = params.claudeUsage ?? null;

  const hasClaude =
    Boolean(claudeUsage?.available && (claudeUsage.groups?.length ?? 0) > 0) ||
    Boolean(params.claudeDetected) ||
    Boolean(params.providerModels?.claude_code?.available);
  const hasAgy =
    Boolean(agyUsage?.available && (agyUsage.groups?.length ?? 0) > 0) ||
    params.antigravityDetected === true ||
    Boolean(params.providerModels?.antigravity?.available);

  const geminiSection = buildAntigravityUsageSection(agyUsage);
  const claudeSection = buildClaudeUsageSection(claudeUsage);

  const sections: UsageSection[] = [];
  if (isClaude) {
    sections.push(claudeSection);
    if (hasAgy) sections.push(geminiSection);
  } else {
    sections.push(geminiSection);
    if (hasClaude) sections.push(claudeSection);
  }

  const fetchedAt = latestTimestamp(agyUsage?.fetched_at, claudeUsage?.fetched_at);

  if (isClaude) {
    const groups = claudeUsage?.groups ?? [];
    const available = Boolean(claudeUsage?.available && groups.length > 0);
    if (!available) {
      return {
        supported: true,
        available: false,
        activeGroup: null,
        otherGroups: [],
        sections,
        weeklyBucket: null,
        fiveHourBucket: null,
        orderedBuckets: [],
        primaryRingPct: 0,
        secondaryRingPct: null,
        summaryText: 'Claude usage — Click for details',
        error: claudeUsage?.error ?? null,
        fetchedAt
      };
    }

    const activeGroup = groups[0];
    const orderedBuckets = orderGroupBuckets(groups.flatMap((g) => g.buckets));
    const weeklyBucket = orderedBuckets.find(isWeeklyBucket) ?? null;
    const fiveHourBucket = orderedBuckets.find(isFiveHourBucket) ?? null;

    const primaryBucket = weeklyBucket ?? orderedBuckets[0] ?? null;
    const secondaryBucket =
      fiveHourBucket && fiveHourBucket !== primaryBucket
        ? fiveHourBucket
        : orderedBuckets.find((b) => b !== primaryBucket) ?? null;

    const primaryRingPct = clampUsedPct(primaryBucket?.used_pct);
    const secondaryRingPct = secondaryBucket ? clampUsedPct(secondaryBucket.used_pct) : null;

    const bucketParts = orderedBuckets
      .slice(0, 2)
      .map((b) => `${formatBucketShortName(b)}: ${clampUsedPct(b.used_pct)}% used`);
    const summaryText =
      bucketParts.length > 0
        ? `Claude · ${bucketParts.join(' · ')} — Click for breakdown`
        : 'Claude — Click for breakdown';

    return {
      supported: true,
      available: true,
      activeGroup,
      otherGroups: [],
      sections,
      weeklyBucket,
      fiveHourBucket,
      orderedBuckets,
      primaryRingPct,
      secondaryRingPct,
      summaryText,
      error: null,
      fetchedAt
    };
  }

  // Antigravity (Gemini) active
  const groups = agyUsage?.groups ?? [];
  const available = Boolean(agyUsage?.available && groups.length > 0);

  if (!available) {
    return {
      supported: true,
      available: false,
      activeGroup: null,
      otherGroups: [],
      sections,
      weeklyBucket: null,
      fiveHourBucket: null,
      orderedBuckets: [],
      primaryRingPct: 0,
      secondaryRingPct: null,
      summaryText: 'Usage unavailable — Click for details',
      error: agyUsage?.error ?? null,
      fetchedAt
    };
  }

  const activeGroup = findUsageGroupForModel(params.modelId, params.providerModels, groups);
  const otherGroups = groups.filter((g) => g !== activeGroup);
  const orderedBuckets = activeGroup ? orderGroupBuckets(activeGroup.buckets) : [];
  const weeklyBucket = orderedBuckets.find(isWeeklyBucket) ?? null;
  const fiveHourBucket = orderedBuckets.find(isFiveHourBucket) ?? null;

  const primaryBucket = weeklyBucket ?? orderedBuckets[0] ?? null;
  const secondaryBucket =
    fiveHourBucket && fiveHourBucket !== primaryBucket
      ? fiveHourBucket
      : orderedBuckets.find((b) => b !== primaryBucket) ?? null;

  const primaryRingPct = clampUsedPct(primaryBucket?.used_pct);
  const secondaryRingPct = secondaryBucket ? clampUsedPct(secondaryBucket.used_pct) : null;

  const bucketParts = orderedBuckets.map(
    (b) => `${formatBucketShortName(b)}: ${clampUsedPct(b.used_pct)}% used`
  );
  const groupLabel = formatGroupDisplayName(activeGroup);
  const summaryText =
    bucketParts.length > 0
      ? `${groupLabel} · ${bucketParts.join(' · ')} — Click for breakdown`
      : `${groupLabel} — Click for breakdown`;

  return {
    supported: true,
    available: true,
    activeGroup,
    otherGroups,
    sections,
    weeklyBucket,
    fiveHourBucket,
    orderedBuckets,
    primaryRingPct,
    secondaryRingPct,
    summaryText,
    error: null,
    fetchedAt
  };
}
