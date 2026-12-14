import type { ParsedDiffFile } from './diff';
import type {
  ChangeGuideChapter,
  ChangeGuideFile,
  ChangeGuideResponse,
  ChangeGuideScope,
  ChangeGuideStats,
  FileCategory,
  ReversibilityLevel,
  ReviewTier,
  RiskLevel
} from './types';

export type ChangesView = 'guide' | 'diff';
export type DiffTierFilter = 'all' | 'worth_review' | 'hide_low_priority';

export interface GuideDisplayOptions {
  minimizeTests: boolean;
  hideReviewed: boolean;
  showLowPriorityInline: boolean;
}

export const DEFAULT_GUIDE_DISPLAY_OPTIONS: GuideDisplayOptions = {
  minimizeTests: true,
  hideReviewed: false,
  showLowPriorityInline: false
};

export const GUIDE_DISPLAY_OPTIONS_STORAGE_KEY = 'clankers.changeGuide.displayOptions';

export const CHANGE_GUIDE_SCOPES: { id: ChangeGuideScope; label: string; hint: string }[] = [
  { id: 'auto', label: 'Auto', hint: 'Branch changes when ahead of base, otherwise uncommitted' },
  { id: 'branch', label: 'Branch', hint: 'Everything since the merge-base with the base branch' },
  { id: 'uncommitted', label: 'Uncommitted', hint: 'Working tree changes against HEAD' }
];

export const DIFF_TIER_FILTERS: { id: DiffTierFilter; label: string; hint: string }[] = [
  { id: 'all', label: 'All', hint: 'Every changed file' },
  { id: 'worth_review', label: 'Worth Review', hint: 'Unreviewed Must Review and Skim files' },
  { id: 'hide_low_priority', label: 'Hide Low Priority', hint: 'Hide lockfiles, generated files, docs and formatting' }
];

const TIER_LABELS: Record<ReviewTier, string> = {
  must_review: 'Must Review',
  skim: 'Skim',
  low_priority: 'Low Priority'
};

const RISK_LABELS: Record<RiskLevel, string> = {
  low: 'Low risk',
  typical: 'Typical risk',
  high: 'High risk',
  very_high: 'Very high risk'
};

const REVERSIBILITY_LABELS: Record<ReversibilityLevel, string> = {
  two_way: 'Two-Way Door',
  costly: 'Costly Rollback',
  one_way: 'One-Way Door'
};

const CATEGORY_LABELS: Record<FileCategory, string> = {
  implementation: 'implementation',
  schema_migration: 'schema',
  api_contract: 'API contract',
  security_auth: 'security',
  infra_config: 'infra',
  ui: 'UI',
  test: 'tests',
  documentation: 'docs',
  lockfile: 'lockfiles',
  generated: 'generated',
  formatting: 'formatting',
  rename: 'renames',
  asset: 'assets'
};

export function tierLabel(tier: ReviewTier): string {
  return TIER_LABELS[tier] ?? tier;
}

export function riskLabel(risk: RiskLevel): string {
  return RISK_LABELS[risk] ?? risk;
}

export function reversibilityLabel(reversibility: ReversibilityLevel): string {
  return REVERSIBILITY_LABELS[reversibility] ?? reversibility;
}

export function categoryLabel(category: FileCategory): string {
  return CATEGORY_LABELS[category] ?? category;
}

export function isElevatedRisk(risk: RiskLevel): boolean {
  return risk === 'high' || risk === 'very_high';
}

/** Reversibility only earns visual weight when rollback is not free. */
export function isNotableReversibility(reversibility: ReversibilityLevel): boolean {
  return reversibility === 'one_way' || reversibility === 'costly';
}

export function formatChapterIndex(index: number, total: number): string {
  const pad = (n: number) => String(Math.max(0, Math.trunc(n))).padStart(2, '0');
  return `${pad(index)} / ${pad(total)}`;
}

export function formatCount(n: number): string {
  return Math.max(0, Math.trunc(n)).toLocaleString('en-US');
}

export function splitPath(path: string): { dir: string; name: string } {
  const idx = path.lastIndexOf('/');
  if (idx === -1) return { dir: '', name: path };
  return { dir: path.slice(0, idx + 1), name: path.slice(idx + 1) };
}

export function guideFiles(guide: ChangeGuideResponse | null | undefined): ChangeGuideFile[] {
  if (!guide) return [];
  return [...guide.chapters.flatMap((chapter) => chapter.files), ...guide.low_priority.files];
}

export function buildFileMetaIndex(
  guide: ChangeGuideResponse | null | undefined
): Record<string, ChangeGuideFile> {
  const index: Record<string, ChangeGuideFile> = {};
  for (const file of guideFiles(guide)) {
    index[file.path] = file;
  }
  return index;
}

/** Path used to key a parsed diff file against guide metadata and reviewed state. */
export function parsedFileKey(file: Pick<ParsedDiffFile, 'newPath' | 'displayPath'>): string {
  return file.newPath || file.displayPath;
}

export function indexParsedFilesByPath(files: ParsedDiffFile[]): Map<string, ParsedDiffFile> {
  const index = new Map<string, ParsedDiffFile>();
  for (const file of files) {
    for (const key of [file.newPath, file.oldPath, file.displayPath]) {
      if (key && key !== '/dev/null' && !index.has(key)) index.set(key, file);
    }
  }
  return index;
}

export function isWorthReview(file: Pick<ChangeGuideFile, 'tier'>): boolean {
  return file.tier !== 'low_priority';
}

export interface ReviewProgress {
  reviewed: number;
  total: number;
  ratio: number;
}

export function computeReviewProgress(
  guide: ChangeGuideResponse | null | undefined,
  reviewed: ReadonlySet<string>
): ReviewProgress {
  const worth = guideFiles(guide).filter(isWorthReview);
  const done = worth.filter((file) => reviewed.has(file.path)).length;
  return {
    reviewed: done,
    total: worth.length,
    ratio: worth.length === 0 ? 0 : done / worth.length
  };
}

export function toggleReviewedPath(reviewed: readonly string[], path: string): string[] {
  return reviewed.includes(path)
    ? reviewed.filter((p) => p !== path)
    : [...reviewed, path];
}

export function isFileCollapsedByDefault(
  file: Pick<ChangeGuideFile, 'tier' | 'category' | 'default_collapsed'>,
  reviewed: boolean,
  options: Pick<GuideDisplayOptions, 'minimizeTests'>
): boolean {
  if (reviewed) return true;
  if (file.tier !== 'must_review') return true;
  if (options.minimizeTests && file.category === 'test') return true;
  return file.default_collapsed;
}

export function visibleChapterFiles(
  chapter: Pick<ChangeGuideChapter, 'files'>,
  reviewed: ReadonlySet<string>,
  options: Pick<GuideDisplayOptions, 'hideReviewed'>
): ChangeGuideFile[] {
  if (!options.hideReviewed) return chapter.files;
  return chapter.files.filter((file) => !reviewed.has(file.path));
}

export function filterParsedFilesByTier(
  files: ParsedDiffFile[],
  meta: Record<string, ChangeGuideFile>,
  filter: DiffTierFilter,
  reviewed: ReadonlySet<string>
): ParsedDiffFile[] {
  if (filter === 'all') return files;
  return files.filter((file) => {
    const key = parsedFileKey(file);
    const tier = meta[key]?.tier ?? meta[file.oldPath]?.tier;
    // Unclassified files stay visible: hiding something the guide never saw would lose truth.
    if (!tier) return true;
    if (tier === 'low_priority') return false;
    if (filter === 'worth_review') return !reviewed.has(key);
    return true;
  });
}

export function lowPriorityCategories(files: Pick<ChangeGuideFile, 'category'>[]): string {
  const seen: string[] = [];
  for (const file of files) {
    const label = categoryLabel(file.category);
    if (!seen.includes(label)) seen.push(label);
  }
  return seen.join(', ');
}

export function sumLineDeltas(files: Pick<ChangeGuideFile, 'additions' | 'deletions'>[]): {
  additions: number;
  deletions: number;
} {
  return files.reduce(
    (acc, file) => ({
      additions: acc.additions + file.additions,
      deletions: acc.deletions + file.deletions
    }),
    { additions: 0, deletions: 0 }
  );
}

export function rawLocTitle(stats: ChangeGuideStats): string {
  return `Implementation-first count excludes Low Priority files. Total including all files: +${formatCount(stats.total_additions)} −${formatCount(stats.total_deletions)}`;
}

export function hasHiddenLowPriorityLoc(stats: ChangeGuideStats): boolean {
  return (
    stats.total_additions !== stats.reviewable_additions ||
    stats.total_deletions !== stats.reviewable_deletions
  );
}

export function tierBreakdown(stats: ChangeGuideStats): { tier: ReviewTier; count: number }[] {
  return [
    { tier: 'must_review' as const, count: stats.must_review_files },
    { tier: 'skim' as const, count: stats.skim_files },
    { tier: 'low_priority' as const, count: stats.low_priority_files }
  ].filter((entry) => entry.count > 0);
}

/** A chapter is quiet when nothing in it demands a careful read. */
export function isQuietChapter(chapter: Pick<ChangeGuideChapter, 'tier' | 'intent_mismatch'>): boolean {
  return chapter.tier !== 'must_review' && !chapter.intent_mismatch;
}

export function stepIndex(current: number, delta: number, length: number): number {
  if (length <= 0) return -1;
  if (current < 0) return delta >= 0 ? 0 : length - 1;
  return Math.min(length - 1, Math.max(0, current + delta));
}

export function parseDisplayOptions(raw: unknown): GuideDisplayOptions {
  if (!raw || typeof raw !== 'object') return { ...DEFAULT_GUIDE_DISPLAY_OPTIONS };
  const value = raw as Record<string, unknown>;
  const pick = (key: keyof GuideDisplayOptions) =>
    typeof value[key] === 'boolean' ? (value[key] as boolean) : DEFAULT_GUIDE_DISPLAY_OPTIONS[key];
  return {
    minimizeTests: pick('minimizeTests'),
    hideReviewed: pick('hideReviewed'),
    showLowPriorityInline: pick('showLowPriorityInline')
  };
}

export function loadDisplayOptions(storage: Pick<Storage, 'getItem'> | null): GuideDisplayOptions {
  try {
    const raw = storage?.getItem(GUIDE_DISPLAY_OPTIONS_STORAGE_KEY);
    return parseDisplayOptions(raw ? JSON.parse(raw) : null);
  } catch {
    // Corrupt or blocked storage must not break the panel; defaults are safe.
    return { ...DEFAULT_GUIDE_DISPLAY_OPTIONS };
  }
}

export function saveDisplayOptions(
  storage: Pick<Storage, 'setItem'> | null,
  options: GuideDisplayOptions
): void {
  try {
    storage?.setItem(GUIDE_DISPLAY_OPTIONS_STORAGE_KEY, JSON.stringify(options));
  } catch {
    // Storage may be full or unavailable (private mode); the in-memory value still applies.
  }
}
