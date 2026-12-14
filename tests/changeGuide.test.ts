import { describe, expect, test } from 'bun:test';
import {
  DEFAULT_GUIDE_DISPLAY_OPTIONS,
  GUIDE_DISPLAY_OPTIONS_STORAGE_KEY,
  buildFileMetaIndex,
  categoryLabel,
  computeReviewProgress,
  filterParsedFilesByTier,
  formatChapterIndex,
  formatCount,
  guideFiles,
  hasHiddenLowPriorityLoc,
  indexParsedFilesByPath,
  isElevatedRisk,
  isFileCollapsedByDefault,
  isNotableReversibility,
  isQuietChapter,
  loadDisplayOptions,
  lowPriorityCategories,
  parseDisplayOptions,
  parsedFileKey,
  rawLocTitle,
  reversibilityLabel,
  riskLabel,
  saveDisplayOptions,
  splitPath,
  stepIndex,
  sumLineDeltas,
  tierBreakdown,
  tierLabel,
  toggleReviewedPath,
  visibleChapterFiles
} from '../src/lib/changeGuide';
import { parseUnifiedDiff } from '../src/lib/diff';
import type {
  ChangeGuideChapter,
  ChangeGuideFile,
  ChangeGuideResponse
} from '../src/lib/types';

function file(path: string, overrides: Partial<ChangeGuideFile> = {}): ChangeGuideFile {
  return {
    path,
    status: 'M',
    tier: 'must_review',
    category: 'implementation',
    risk: 'typical',
    reversibility: 'two_way',
    additions: 10,
    deletions: 2,
    reason: '',
    signals: [],
    default_collapsed: false,
    ...overrides
  };
}

function chapter(id: string, files: ChangeGuideFile[], overrides: Partial<ChangeGuideChapter> = {}): ChangeGuideChapter {
  return {
    id,
    index: 1,
    title: `Chapter ${id}`,
    tier: 'must_review',
    risk: 'typical',
    reversibility: 'two_way',
    narrative: 'Why this exists.',
    why_review: '',
    intent_mismatch: null,
    files,
    ...overrides
  };
}

function guide(overrides: Partial<ChangeGuideResponse> = {}): ChangeGuideResponse {
  return {
    available: true,
    error: null,
    source: 'deterministic',
    scope: 'branch',
    requested_scope: 'auto',
    branch: 'feat/guide',
    base_ref: 'main',
    diff_fingerprint: 'abc',
    generated_at: '2026-12-14T00:00:00Z',
    title: 'Add change guide',
    summary: 'Summary',
    overall_risk: 'high',
    overall_reversibility: 'one_way',
    stats: {
      reviewable_additions: 30,
      reviewable_deletions: 6,
      total_additions: 1300,
      total_deletions: 806,
      must_review_files: 2,
      skim_files: 1,
      low_priority_files: 1
    },
    chapters: [
      chapter('ch-1', [
        file('backend/src/db.rs', { category: 'schema_migration', reversibility: 'one_way' }),
        file('backend/src/routes.rs')
      ]),
      chapter('ch-2', [file('src/App.svelte', { tier: 'skim', category: 'ui', default_collapsed: true })], {
        tier: 'skim'
      })
    ],
    low_priority: {
      summary: 'Lockfiles',
      files: [
        file('bun.lock', {
          tier: 'low_priority',
          category: 'lockfile',
          additions: 1270,
          deletions: 800,
          default_collapsed: true
        })
      ]
    },
    reviewed_files: [],
    raw_diff: '',
    truncated: false,
    ...overrides
  };
}

const RAW_DIFF = [
  'diff --git a/src/a.ts b/src/a.ts',
  '--- a/src/a.ts',
  '+++ b/src/a.ts',
  '@@ -1,1 +1,2 @@',
  ' const a = 1;',
  '+const b = 2;',
  'diff --git a/old/name.ts b/new/name.ts',
  'similarity index 90%',
  'rename from old/name.ts',
  'rename to new/name.ts',
  '--- a/old/name.ts',
  '+++ b/new/name.ts',
  '@@ -1,1 +1,1 @@',
  '-x',
  '+y',
  'diff --git a/bun.lock b/bun.lock',
  '--- a/bun.lock',
  '+++ b/bun.lock',
  '@@ -1,1 +1,1 @@',
  '-old',
  '+new',
  ''
].join('\n');

describe('formatting helpers', () => {
  test('formatChapterIndex zero-pads index and total', () => {
    expect(formatChapterIndex(1, 4)).toBe('01 / 04');
    expect(formatChapterIndex(12, 12)).toBe('12 / 12');
    expect(formatChapterIndex(-3, 2)).toBe('00 / 02');
  });

  test('formatCount adds thousands separators and clamps negatives', () => {
    expect(formatCount(1240)).toBe('1,240');
    expect(formatCount(7)).toBe('7');
    expect(formatCount(-5)).toBe('0');
  });

  test('labels map every enum value to human copy', () => {
    expect(tierLabel('must_review')).toBe('Must Review');
    expect(tierLabel('skim')).toBe('Skim');
    expect(tierLabel('low_priority')).toBe('Low Priority');
    expect(riskLabel('very_high')).toBe('Very high risk');
    expect(riskLabel('low')).toBe('Low risk');
    expect(reversibilityLabel('one_way')).toBe('One-Way Door');
    expect(reversibilityLabel('costly')).toBe('Costly Rollback');
    expect(reversibilityLabel('two_way')).toBe('Two-Way Door');
    expect(categoryLabel('lockfile')).toBe('lockfiles');
    expect(categoryLabel('documentation')).toBe('docs');
  });

  test('only high risk and non-free rollbacks are elevated', () => {
    expect(isElevatedRisk('high')).toBe(true);
    expect(isElevatedRisk('very_high')).toBe(true);
    expect(isElevatedRisk('typical')).toBe(false);
    expect(isElevatedRisk('low')).toBe(false);
    expect(isNotableReversibility('one_way')).toBe(true);
    expect(isNotableReversibility('costly')).toBe(true);
    expect(isNotableReversibility('two_way')).toBe(false);
  });

  test('splitPath separates directory and filename', () => {
    expect(splitPath('src/lib/a.ts')).toEqual({ dir: 'src/lib/', name: 'a.ts' });
    expect(splitPath('README.md')).toEqual({ dir: '', name: 'README.md' });
  });
});

describe('guide indexing', () => {
  test('guideFiles lists chapter files then low-priority files', () => {
    expect(guideFiles(guide()).map((f) => f.path)).toEqual([
      'backend/src/db.rs',
      'backend/src/routes.rs',
      'src/App.svelte',
      'bun.lock'
    ]);
    expect(guideFiles(null)).toEqual([]);
  });

  test('buildFileMetaIndex keys every file by path', () => {
    const index = buildFileMetaIndex(guide());
    expect(Object.keys(index)).toHaveLength(4);
    expect(index['bun.lock'].tier).toBe('low_priority');
    expect(index['src/App.svelte'].tier).toBe('skim');
  });

  test('indexParsedFilesByPath resolves new, old and display paths', () => {
    const parsed = parseUnifiedDiff(RAW_DIFF);
    const index = indexParsedFilesByPath(parsed);
    expect(index.get('src/a.ts')?.additions).toBe(1);
    expect(index.get('new/name.ts')).toBe(index.get('old/name.ts'));
    expect(index.get('bun.lock')).toBeDefined();
    expect(index.has('/dev/null')).toBe(false);
  });

  test('parsedFileKey prefers the new path', () => {
    expect(parsedFileKey({ newPath: 'b.ts', displayPath: 'a.ts → b.ts' })).toBe('b.ts');
    expect(parsedFileKey({ newPath: '', displayPath: 'a.ts' })).toBe('a.ts');
  });
});

describe('review progress', () => {
  test('counts only worth-review files', () => {
    const progress = computeReviewProgress(guide(), new Set(['backend/src/db.rs', 'bun.lock']));
    expect(progress).toEqual({ reviewed: 1, total: 3, ratio: 1 / 3 });
  });

  test('empty guide has zero ratio instead of NaN', () => {
    const empty = guide({ chapters: [], low_priority: { summary: '', files: [] } });
    expect(computeReviewProgress(empty, new Set())).toEqual({ reviewed: 0, total: 0, ratio: 0 });
  });

  test('toggleReviewedPath adds and removes without mutating input', () => {
    const start = ['a'];
    const added = toggleReviewedPath(start, 'b');
    expect(added).toEqual(['a', 'b']);
    expect(start).toEqual(['a']);
    expect(toggleReviewedPath(added, 'a')).toEqual(['b']);
  });
});

describe('collapse & visibility rules', () => {
  const opts = { minimizeTests: false };

  test('must-review files open by default; skim and low priority stay collapsed', () => {
    expect(isFileCollapsedByDefault(file('a'), false, opts)).toBe(false);
    expect(isFileCollapsedByDefault(file('a', { tier: 'skim' }), false, opts)).toBe(true);
    expect(isFileCollapsedByDefault(file('a', { tier: 'low_priority' }), false, opts)).toBe(true);
  });

  test('reviewed files always collapse', () => {
    expect(isFileCollapsedByDefault(file('a'), true, opts)).toBe(true);
  });

  test('minimize tests collapses must-review test files', () => {
    const t = file('a.test.ts', { category: 'test' });
    expect(isFileCollapsedByDefault(t, false, { minimizeTests: true })).toBe(true);
    expect(isFileCollapsedByDefault(t, false, { minimizeTests: false })).toBe(false);
  });

  test('backend default_collapsed is honoured for must-review files', () => {
    expect(isFileCollapsedByDefault(file('a', { default_collapsed: true }), false, opts)).toBe(true);
  });

  test('visibleChapterFiles hides reviewed files only when asked', () => {
    const ch = chapter('x', [file('a'), file('b')]);
    const reviewed = new Set(['a']);
    expect(visibleChapterFiles(ch, reviewed, { hideReviewed: false }).map((f) => f.path)).toEqual(['a', 'b']);
    expect(visibleChapterFiles(ch, reviewed, { hideReviewed: true }).map((f) => f.path)).toEqual(['b']);
  });

  test('quiet chapters are non-must-review chapters without intent mismatch', () => {
    expect(isQuietChapter({ tier: 'skim', intent_mismatch: null })).toBe(true);
    expect(isQuietChapter({ tier: 'must_review', intent_mismatch: null })).toBe(false);
    expect(isQuietChapter({ tier: 'skim', intent_mismatch: 'Touches auth' })).toBe(false);
  });
});

describe('diff tier filter', () => {
  const parsed = parseUnifiedDiff(RAW_DIFF);
  const meta = {
    'src/a.ts': file('src/a.ts'),
    'old/name.ts': file('old/name.ts', { tier: 'skim' }),
    'bun.lock': file('bun.lock', { tier: 'low_priority' })
  };
  const paths = (files: typeof parsed) => files.map(parsedFileKey);

  test('all keeps every file', () => {
    expect(paths(filterParsedFilesByTier(parsed, meta, 'all', new Set()))).toEqual([
      'src/a.ts',
      'new/name.ts',
      'bun.lock'
    ]);
  });

  test('hide low priority drops low-priority files and falls back to old path metadata', () => {
    expect(paths(filterParsedFilesByTier(parsed, meta, 'hide_low_priority', new Set()))).toEqual([
      'src/a.ts',
      'new/name.ts'
    ]);
  });

  test('worth review additionally drops reviewed files', () => {
    expect(paths(filterParsedFilesByTier(parsed, meta, 'worth_review', new Set(['src/a.ts'])))).toEqual([
      'new/name.ts'
    ]);
  });

  test('files missing from the guide stay visible', () => {
    expect(paths(filterParsedFilesByTier(parsed, {}, 'worth_review', new Set()))).toHaveLength(3);
  });
});

describe('stats & low-priority summary', () => {
  test('lowPriorityCategories de-duplicates labels in order', () => {
    const files = [
      file('a', { category: 'lockfile' }),
      file('b', { category: 'generated' }),
      file('c', { category: 'lockfile' }),
      file('d', { category: 'documentation' })
    ];
    expect(lowPriorityCategories(files)).toBe('lockfiles, generated, docs');
  });

  test('sumLineDeltas totals additions and deletions', () => {
    expect(sumLineDeltas([file('a'), file('b', { additions: 5, deletions: 1 })])).toEqual({
      additions: 15,
      deletions: 3
    });
  });

  test('hidden LOC indicator appears only when totals differ', () => {
    const g = guide();
    expect(hasHiddenLowPriorityLoc(g.stats)).toBe(true);
    expect(
      hasHiddenLowPriorityLoc({ ...g.stats, total_additions: 30, total_deletions: 6 })
    ).toBe(false);
    expect(rawLocTitle(g.stats)).toContain('+1,300 −806');
  });

  test('tierBreakdown omits empty tiers', () => {
    const g = guide();
    expect(tierBreakdown({ ...g.stats, skim_files: 0 })).toEqual([
      { tier: 'must_review', count: 2 },
      { tier: 'low_priority', count: 1 }
    ]);
  });
});

describe('keyboard stepping', () => {
  test('stepIndex starts at the edges and clamps', () => {
    expect(stepIndex(-1, 1, 3)).toBe(0);
    expect(stepIndex(-1, -1, 3)).toBe(2);
    expect(stepIndex(0, -1, 3)).toBe(0);
    expect(stepIndex(2, 1, 3)).toBe(2);
    expect(stepIndex(1, 1, 3)).toBe(2);
    expect(stepIndex(0, 1, 0)).toBe(-1);
  });
});

describe('display options persistence', () => {
  test('parseDisplayOptions falls back per field', () => {
    expect(parseDisplayOptions(null)).toEqual(DEFAULT_GUIDE_DISPLAY_OPTIONS);
    expect(parseDisplayOptions({ hideReviewed: true, minimizeTests: 'yes' })).toEqual({
      ...DEFAULT_GUIDE_DISPLAY_OPTIONS,
      hideReviewed: true
    });
  });

  test('save then load round-trips through storage', () => {
    const data = new Map<string, string>();
    const storage = {
      getItem: (k: string) => data.get(k) ?? null,
      setItem: (k: string, v: string) => void data.set(k, v)
    };
    const options = { minimizeTests: false, hideReviewed: true, showLowPriorityInline: true };
    saveDisplayOptions(storage, options);
    expect(data.has(GUIDE_DISPLAY_OPTIONS_STORAGE_KEY)).toBe(true);
    expect(loadDisplayOptions(storage)).toEqual(options);
  });

  test('corrupt or missing storage yields defaults', () => {
    expect(loadDisplayOptions({ getItem: () => '{not json' })).toEqual(DEFAULT_GUIDE_DISPLAY_OPTIONS);
    expect(loadDisplayOptions(null)).toEqual(DEFAULT_GUIDE_DISPLAY_OPTIONS);
  });
});
