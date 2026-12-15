<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    AlertTriangle,
    ArrowUpRight,
    Check,
    Copy,
    FolderOpen,
    ChevronDown,
    ChevronRight,
    CircleCheck,
    FileCode2,
    FileText,
    FlaskConical,
    RefreshCw
  } from 'lucide-svelte';
  import { parseUnifiedDiff } from '../diff';
  import { scrollBehavior } from '../stickToBottom';
  import {
    categoryLabel,
    computeReviewProgress,
    formatChapterIndex,
    formatCount,
    guideFiles,
    hasHiddenLowPriorityLoc,
    indexParsedFilesByPath,
    isElevatedRisk,
    isFileCollapsedByDefault,
    isNotableReversibility,
    isQuietChapter,
    lowPriorityCategories,
    rawLocTitle,
    reversibilityLabel,
    riskLabel,
    splitPath,
    stepIndex,
    sumLineDeltas,
    tierBreakdown,
    tierLabel,
    visibleChapterFiles,
    type GuideDisplayOptions
  } from '../changeGuide';
  import DiffFileBody from './DiffFileBody.svelte';
  import type { ChangeGuideChapter, ChangeGuideFile, ChangeGuideResponse } from '../types';

  interface Props {
    guide: ChangeGuideResponse;
    reviewed: Set<string>;
    options: GuideDisplayOptions;
    onToggleReviewed: (path: string) => void;
    onOpenInDiff: (path: string) => void;
    /** Set when a background refresh failed; the last good guide stays on screen, marked stale. */
    refreshError?: string | null;
    onRetry?: () => void;
    /** Absolute repo root, used to reveal truncated files on disk. */
    repoRoot?: string | null;
    onCopyPath?: (path: string) => void;
  }

  let {
    guide,
    reviewed,
    options,
    onToggleReviewed,
    onOpenInDiff,
    refreshError = null,
    onRetry,
    repoRoot = null,
    onCopyPath
  }: Props = $props();

  const uid = $props.id();
  const lowHeadingId = `${uid}-low-heading`;
  const lowListId = `${uid}-low-list`;

  let rootEl = $state<HTMLDivElement | null>(null);
  let collapseOverrides = $state<Record<string, boolean>>({});
  let expandedNarratives = $state<Record<string, boolean>>({});
  let lowOpen = $state(false);
  let lowPeek = $state<Record<string, boolean>>({});
  let activeChapterId = $state<string | null>(null);
  let focusedPath = $state<string | null>(null);
  let showRawLoc = $state(false);

  const parsedIndex = $derived(
    indexParsedFilesByPath(
      parseUnifiedDiff(guide.raw_diff, guideFiles(guide), { truncated: guide.truncated })
    )
  );
  // DOM ids derive from position, not path text, so odd characters in paths can't collide.
  const fileDomIndex = $derived(new Map(guideFiles(guide).map((file, i) => [file.path, i])));
  const canReveal = $derived(
    Boolean(repoRoot) && typeof window !== 'undefined' && Boolean(window.clankers?.showItemInFolder)
  );
  const progress = $derived(computeReviewProgress(guide, reviewed));
  const chapterCount = $derived(guide.chapters.length);
  const lowFiles = $derived(guide.low_priority.files);
  const lowDelta = $derived(sumLineDeltas(lowFiles));
  const lowCategories = $derived(lowPriorityCategories(lowFiles));
  const breakdown = $derived(tierBreakdown(guide.stats));
  const isEmpty = $derived(chapterCount === 0 && lowFiles.length === 0);
  const scopeLine = $derived(
    guide.scope === 'branch' && guide.base_ref
      ? `${guide.branch ?? 'HEAD'} ← ${guide.base_ref}`
      : `${guide.branch ?? 'working tree'} · uncommitted`
  );
  const navPaths = $derived([
    ...guide.chapters.flatMap((chapter) =>
      visibleChapterFiles(chapter, reviewed, options).map((file) => file.path)
    ),
    ...(lowOpen ? lowFiles.map((file) => file.path) : [])
  ]);

  // Live refreshes (~700ms after agent edits) replace the guide while the user reads it.
  // Collapse/peek/narrative state is keyed by path or chapter id, so it carries over;
  // only re-anchor the active chapter when the one being read no longer exists.
  $effect(() => {
    const chapters = guide.chapters;
    untrack(() => {
      if (!activeChapterId || !chapters.some((chapter) => chapter.id === activeChapterId)) {
        activeChapterId = chapters[0]?.id ?? null;
      }
    });
  });

  $effect(() => {
    lowOpen = options.showLowPriorityInline;
  });

  $effect(() => {
    const root = rootEl;
    void guide.chapters;
    if (!root || typeof IntersectionObserver === 'undefined') return;
    const observer = new IntersectionObserver(
      (entries) => {
        const visible = entries
          .filter((entry) => entry.isIntersecting)
          .sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
        const id = visible[0]?.target.getAttribute('data-chapter-id');
        if (id) activeChapterId = id;
      },
      { rootMargin: '-10% 0px -65% 0px', threshold: 0 }
    );
    root.querySelectorAll('[data-chapter-id]').forEach((el) => observer.observe(el));
    return () => observer.disconnect();
  });

  // Delegated listeners: the region is a landmark, not a control, but owns j/k/v navigation.
  $effect(() => {
    const root = rootEl;
    if (!root) return;
    root.addEventListener('keydown', handleKeydown);
    root.addEventListener('focusin', handleFocusIn);
    return () => {
      root.removeEventListener('keydown', handleKeydown);
      root.removeEventListener('focusin', handleFocusIn);
    };
  });

  function isReviewed(path: string): boolean {
    return reviewed.has(path);
  }

  function isCollapsed(file: ChangeGuideFile): boolean {
    return (
      collapseOverrides[file.path] ??
      isFileCollapsedByDefault(file, isReviewed(file.path), options)
    );
  }

  function setCollapsed(path: string, collapsed: boolean) {
    collapseOverrides = { ...collapseOverrides, [path]: collapsed };
  }

  function toggleReviewed(file: ChangeGuideFile) {
    const next = !isReviewed(file.path);
    onToggleReviewed(file.path);
    setCollapsed(file.path, next);
  }

  function chapterDomId(index: number): string {
    return `${uid}-chapter-${index}`;
  }

  function fileDomId(path: string, kind: 'body' | 'peek'): string {
    return `${uid}-${kind}-${fileDomIndex.get(path) ?? 'x'}`;
  }

  function revealFile(path: string) {
    const root = repoRoot?.replace(/[\\/]+$/, '');
    if (!root) return;
    void window.clankers?.showItemInFolder?.(`${root}/${path}`);
  }

  function fileCardSelector(path: string): string {
    return `[data-guide-path="${CSS.escape(path)}"]`;
  }

  async function focusFile(path: string, expand: boolean) {
    focusedPath = path;
    if (expand) {
      if (lowFiles.some((file) => file.path === path)) {
        lowOpen = true;
        lowPeek = { ...lowPeek, [path]: true };
      } else {
        setCollapsed(path, false);
      }
    }
    await tick();
    const card = rootEl?.querySelector<HTMLElement>(fileCardSelector(path));
    if (!card) return;
    card.scrollIntoView({ block: 'nearest', behavior: scrollBehavior(true) });
    card.querySelector<HTMLElement>('[data-guide-focus]')?.focus({ preventScroll: true });
  }

  async function jumpToChapter(chapter: ChangeGuideChapter) {
    activeChapterId = chapter.id;
    await tick();
    const el = rootEl?.querySelector<HTMLElement>(
      `[data-chapter-id="${CSS.escape(chapter.id)}"]`
    );
    el?.scrollIntoView({ block: 'start', behavior: scrollBehavior(true) });
    el?.querySelector<HTMLElement>('h3')?.focus({ preventScroll: true });
  }

  function handleFocusIn(e: FocusEvent) {
    const target = e.target instanceof HTMLElement ? e.target : null;
    const path = target?.closest<HTMLElement>('[data-guide-path]')?.dataset.guidePath;
    if (path) focusedPath = path;
    const chapterId = target?.closest<HTMLElement>('[data-chapter-id]')?.dataset.chapterId;
    if (chapterId) activeChapterId = chapterId;
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const target = e.target instanceof HTMLElement ? e.target : null;
    if (target?.closest('textarea, [contenteditable="true"], input:not([type="checkbox"])')) return;

    // Arrow keys stay native so the Guide scrolls; j/k are the file-to-file shortcuts.
    const current = focusedPath ? navPaths.indexOf(focusedPath) : -1;
    if (e.key === 'j') {
      const next = stepIndex(current, 1, navPaths.length);
      if (next < 0) return;
      e.preventDefault();
      void focusFile(navPaths[next], false);
      return;
    }
    if (e.key === 'k') {
      const next = stepIndex(current, -1, navPaths.length);
      if (next < 0) return;
      e.preventDefault();
      void focusFile(navPaths[next], false);
      return;
    }
    if (e.key === 'v' && focusedPath) {
      const file = guideFiles(guide).find((f) => f.path === focusedPath);
      if (!file || file.tier === 'low_priority') return;
      e.preventDefault();
      const wasReviewed = isReviewed(file.path);
      // Resolve the hand-off target before toggling: with "Hide reviewed" on, the toggle
      // drops this file from navPaths and current + 1 would then skip a file.
      let nextPath: string | null = null;
      if (!wasReviewed && current >= 0) {
        if (current < navPaths.length - 1) nextPath = navPaths[current + 1];
        else if (options.hideReviewed && current > 0) nextPath = navPaths[current - 1];
      }
      toggleReviewed(file);
      // Linear-style flow: marking reviewed hands focus to the next file.
      if (nextPath) void focusFile(nextPath, false);
    }
  }

  function fileIcon(file: ChangeGuideFile) {
    if (file.category === 'test') return FlaskConical;
    if (file.category === 'documentation') return FileText;
    return FileCode2;
  }
</script>

{#snippet delta(additions: number, deletions: number)}
  <span class="cg-delta">
    <span class="cg-add" aria-hidden="true">+{formatCount(additions)}</span>
    <span class="cg-del" aria-hidden="true">−{formatCount(deletions)}</span>
    <span class="sr-only">{additions} additions, {deletions} deletions</span>
  </span>
{/snippet}

{#snippet truncatedNotice(path: string)}
  <div class="cg-truncated" role="note">
    <AlertTriangle size={13} aria-hidden="true" />
    <span class="cg-truncated-text">
      Diff truncated at the 200 KB display limit — open the file to see every change.
    </span>
    <span class="cg-truncated-actions">
      {#if canReveal}
        <button
          type="button"
          class="cg-text-btn"
          onclick={() => revealFile(path)}
          aria-label={`Show ${path} in folder`}
        >
          <FolderOpen size={12} aria-hidden="true" />
          <span>Show in folder</span>
        </button>
      {/if}
      {#if onCopyPath}
        <button
          type="button"
          class="cg-text-btn"
          onclick={() => onCopyPath(path)}
          aria-label={`Copy path ${path}`}
        >
          <Copy size={12} aria-hidden="true" />
          <span>Copy path</span>
        </button>
      {/if}
    </span>
  </div>
{/snippet}

{#snippet fileCard(file: ChangeGuideFile)}
  {@const collapsed = isCollapsed(file)}
  {@const done = isReviewed(file.path)}
  {@const parts = splitPath(file.path)}
  {@const parsed = parsedIndex.get(file.path)}
  {@const bodyId = fileDomId(file.path, 'body')}
  {@const Icon = fileIcon(file)}
  <article
    class="cg-card"
    class:collapsed
    class:reviewed={done}
    class:skim={file.tier === 'skim'}
    class:focused={focusedPath === file.path}
    data-guide-path={file.path}
    aria-label={`${file.path}, ${tierLabel(file.tier)}${done ? ', reviewed' : ''}`}
  >
    <div class="cg-card-head">
      <button
        type="button"
        class="cg-card-toggle"
        data-guide-focus
        aria-expanded={!collapsed}
        aria-controls={bodyId}
        onclick={() => setCollapsed(file.path, !collapsed)}
      >
        <span class="cg-chevron" aria-hidden="true">
          {#if collapsed}<ChevronRight size={13} />{:else}<ChevronDown size={13} />{/if}
        </span>
        <span class="cg-card-text">
          <span class="cg-card-path">
            <Icon size={12} class="cg-file-icon" aria-hidden="true" />
            <span class="cg-name">{parts.name}</span>
            {#if parts.dir}<span class="cg-dir">{parts.dir}</span>{/if}
          </span>
          {#if file.reason}
            <span class="cg-card-reason">{file.reason}</span>
          {/if}
        </span>
      </button>
      <div class="cg-card-actions">
        {@render delta(file.additions, file.deletions)}
        <label class="cg-reviewed" class:checked={done} title={done ? 'Reviewed' : 'Mark as reviewed (v)'}>
          <input
            type="checkbox"
            checked={done}
            onchange={() => toggleReviewed(file)}
            aria-label={`Mark ${file.path} as reviewed`}
          />
          <span class="cg-reviewed-text">Reviewed</span>
        </label>
        <button
          type="button"
          class="cg-icon-btn"
          onclick={() => onOpenInDiff(file.path)}
          aria-label={`Open ${file.path} in Diff`}
          title="Open in Diff"
        >
          <ArrowUpRight size={13} />
        </button>
      </div>
    </div>
    {#if !collapsed}
      <div id={bodyId} class="cg-card-body">
        {#if parsed?.truncated}
          {#if parsed.hunks.length > 0}
            <DiffFileBody file={parsed} compact />
          {/if}
          {@render truncatedNotice(file.path)}
        {:else if parsed}
          <DiffFileBody file={parsed} compact />
        {:else if guide.truncated}
          {@render truncatedNotice(file.path)}
        {:else}
          <p class="cg-card-notice">No textual diff available for this file.</p>
        {/if}
      </div>
    {/if}
  </article>
{/snippet}

<div
  bind:this={rootEl}
  class="cg-root"
  role="region"
  aria-label="Change guide"
  aria-keyshortcuts="j k v Enter"
>
  {#if refreshError}
    <div class="cg-stale" role="status" title={refreshError}>
      <AlertTriangle size={12} aria-hidden="true" />
      <span>Stale — couldn't refresh</span>
      {#if onRetry}
        <span class="cg-dot" aria-hidden="true">·</span>
        <button type="button" class="cg-text-btn" onclick={onRetry}>
          <RefreshCw size={11} aria-hidden="true" />
          <span>Retry</span>
        </button>
      {/if}
      <span class="sr-only">: {refreshError}</span>
    </div>
  {/if}
  <header class="cg-head">
    <h2 class="cg-title">{guide.title || 'Changes'}</h2>
    <div class="cg-meta">
      <span class="cg-scope" title={guide.scope === 'branch' ? 'Branch changes since merge-base' : 'Uncommitted changes'}>
        {scopeLine}
      </span>
      <span class="cg-pill" class:ai={guide.source === 'ai'}>
        {guide.source === 'ai' ? 'AI Guide' : 'Instant'}
      </span>
      {#if isElevatedRisk(guide.overall_risk)}
        <span class={`cg-pill risk-${guide.overall_risk}`}>{riskLabel(guide.overall_risk)}</span>
      {/if}
      {#if !isEmpty}
        <span class={`cg-pill rev-${guide.overall_reversibility}`}>
          {reversibilityLabel(guide.overall_reversibility)}
        </span>
      {/if}
    </div>

    {#if !isEmpty}
      <div class="cg-loc">
        {@render delta(guide.stats.reviewable_additions, guide.stats.reviewable_deletions)}
        {#if hasHiddenLowPriorityLoc(guide.stats)}
          <button
            type="button"
            class="cg-star"
            title={rawLocTitle(guide.stats)}
            aria-label={rawLocTitle(guide.stats)}
            aria-pressed={showRawLoc}
            onclick={() => (showRawLoc = !showRawLoc)}
          >*</button>
          {#if showRawLoc}
            <span class="cg-raw-loc">
              {formatCount(guide.stats.total_additions)} / {formatCount(guide.stats.total_deletions)} incl. low priority
            </span>
          {/if}
        {/if}
      </div>
    {/if}

    {#if guide.summary}
      <p class="cg-summary">{guide.summary}</p>
    {/if}

    {#if progress.total > 0}
      <div class="cg-progress">
        <div
          class="cg-progress-track"
          role="progressbar"
          aria-label="Review progress"
          aria-valuemin={0}
          aria-valuemax={progress.total}
          aria-valuenow={progress.reviewed}
          aria-valuetext={`${progress.reviewed} of ${progress.total} worth-review files reviewed`}
        >
          <div class="cg-progress-fill" style:width={`${Math.round(progress.ratio * 100)}%`}></div>
        </div>
        <span class="cg-progress-label" aria-live="polite">
          {progress.reviewed} / {progress.total} worth-review files reviewed
        </span>
      </div>
    {/if}

    {#if breakdown.length > 0}
      <p class="cg-tiers">
        {#each breakdown as entry, i (entry.tier)}
          {#if i > 0}<span class="cg-dot" aria-hidden="true">·</span>{/if}
          <span class={`cg-tier-${entry.tier}`}>{entry.count} {tierLabel(entry.tier)}</span>
        {/each}
      </p>
    {/if}
  </header>

  {#if isEmpty}
    <div class="cg-empty">
      <CircleCheck size={22} aria-hidden="true" />
      <p class="cg-empty-title">Nothing to review</p>
      <p class="cg-empty-sub">
        {guide.scope === 'branch'
          ? `No changes between ${guide.branch ?? 'this branch'} and ${guide.base_ref ?? 'its base'}.`
          : 'The working tree is clean.'}
      </p>
    </div>
  {:else}
    <div class="cg-body">
      {#if chapterCount > 0}
        <nav class="cg-rail" aria-label="Chapters">
          <ol>
            {#each guide.chapters as chapter, i (chapter.id)}
              {@const active = activeChapterId === chapter.id}
              <li>
                <button
                  type="button"
                  class="cg-tick"
                  class:active
                  class:quiet={isQuietChapter(chapter)}
                  aria-current={active ? 'step' : undefined}
                  aria-label={`Chapter ${formatChapterIndex(i + 1, chapterCount)}: ${chapter.title}`}
                  title={chapter.title}
                  onclick={() => void jumpToChapter(chapter)}
                ></button>
              </li>
            {/each}
          </ol>
        </nav>
      {/if}

      <ol class="cg-chapters">
        {#each guide.chapters as chapter, i (chapter.id)}
          {@const quiet = isQuietChapter(chapter)}
          {@const files = visibleChapterFiles(chapter, reviewed, options)}
          {@const clamped = quiet && !expandedNarratives[chapter.id]}
          {@const accent =
            chapter.tier === 'must_review' || chapter.reversibility === 'one_way'}
          <li
            id={chapterDomId(i)}
            class="cg-chapter"
            class:quiet
            class:active={activeChapterId === chapter.id}
            data-chapter-id={chapter.id}
            aria-current={activeChapterId === chapter.id ? 'step' : undefined}
          >
            <div class="cg-narr">
              <div class="cg-index">
                {formatChapterIndex(i + 1, chapterCount)}
                {#if quiet}<span class="cg-index-tier">· {tierLabel(chapter.tier)}</span>{/if}
              </div>
              <h3 class="cg-ch-title" id={`${chapterDomId(i)}-title`} tabindex="-1">
                {chapter.title}
              </h3>
              {#if isElevatedRisk(chapter.risk) || isNotableReversibility(chapter.reversibility)}
                <div class="cg-indicators">
                  {#if isElevatedRisk(chapter.risk)}
                    <span class={`cg-ind risk-${chapter.risk}`}>
                      <span class="cg-ind-dot" aria-hidden="true"></span>{riskLabel(chapter.risk)}
                    </span>
                  {/if}
                  {#if isNotableReversibility(chapter.reversibility)}
                    <span class={`cg-ind rev-${chapter.reversibility}`}>
                      {reversibilityLabel(chapter.reversibility)}
                    </span>
                  {/if}
                </div>
              {/if}

              {#if chapter.narrative}
                <p class="cg-narrative" class:clamped>{chapter.narrative}</p>
                {#if quiet}
                  <button
                    type="button"
                    class="cg-more"
                    aria-expanded={!clamped}
                    onclick={() =>
                      (expandedNarratives = { ...expandedNarratives, [chapter.id]: clamped })}
                  >
                    {clamped ? 'More' : 'Less'}
                  </button>
                {/if}
              {/if}

              {#if chapter.intent_mismatch}
                <div class="cg-callout warn" role="note">
                  <AlertTriangle size={13} aria-hidden="true" />
                  <div>
                    <span class="cg-callout-label">Intent mismatch</span>
                    <span>{chapter.intent_mismatch}</span>
                  </div>
                </div>
              {/if}
              {#if chapter.why_review && (!quiet || !clamped)}
                <div class="cg-callout" class:accent role="note">
                  <div>
                    <span class="cg-callout-label">Why review</span>
                    <span>{chapter.why_review}</span>
                  </div>
                </div>
              {/if}

              {#if files.length > 0}
                <ul class="cg-pills" aria-label={`Files in ${chapter.title}`}>
                  {#each files as file (file.path)}
                    {@const parts = splitPath(file.path)}
                    {@const done = isReviewed(file.path)}
                    {@const Icon = fileIcon(file)}
                    <li>
                      <button
                        type="button"
                        class="cg-pill-btn"
                        class:reviewed={done}
                        class:active={focusedPath === file.path}
                        aria-label={`Show diff for ${file.path}${done ? ' (reviewed)' : ''}`}
                        title={file.reason || file.path}
                        onclick={() => void focusFile(file.path, true)}
                      >
                        <Icon size={12} class="cg-file-icon" aria-hidden="true" />
                        <span class="cg-pill-name">{parts.name}</span>
                        <span class="cg-pill-dir">{parts.dir}</span>
                        <span class="cg-pill-end">
                          {@render delta(file.additions, file.deletions)}
                          {#if done}<Check size={12} class="cg-pill-check" aria-hidden="true" />{/if}
                        </span>
                      </button>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>

            <div class="cg-cards">
              {#if files.length === 0}
                <p class="cg-all-reviewed">
                  <Check size={12} aria-hidden="true" /> All {chapter.files.length} files reviewed
                </p>
              {/if}
              {#each files as file (file.path)}
                {@render fileCard(file)}
              {/each}
            </div>
          </li>
        {/each}
      </ol>
    </div>

    {#if lowFiles.length > 0}
      <section class="cg-low" aria-labelledby={lowHeadingId}>
        <button
          type="button"
          class="cg-low-head"
          aria-expanded={lowOpen}
          aria-controls={lowListId}
          onclick={() => (lowOpen = !lowOpen)}
        >
          <span class="cg-chevron" aria-hidden="true">
            {#if lowOpen}<ChevronDown size={13} />{:else}<ChevronRight size={13} />{/if}
          </span>
          <span id={lowHeadingId} class="cg-low-title">Low Priority</span>
          <span class="cg-dot" aria-hidden="true">·</span>
          <span>{lowFiles.length} {lowFiles.length === 1 ? 'file' : 'files'}</span>
          <span class="cg-dot" aria-hidden="true">·</span>
          {@render delta(lowDelta.additions, lowDelta.deletions)}
          {#if lowCategories}
            <span class="cg-dot" aria-hidden="true">·</span>
            <span class="cg-low-cats">{lowCategories}</span>
          {/if}
        </button>
        {#if lowOpen}
          <ul id={lowListId} class="cg-low-list">
            {#if guide.low_priority.summary}
              <li class="cg-low-summary">{guide.low_priority.summary}</li>
            {/if}
            {#each lowFiles as file (file.path)}
              {@const parts = splitPath(file.path)}
              {@const peek = Boolean(lowPeek[file.path])}
              {@const parsed = parsedIndex.get(file.path)}
              {@const peekId = fileDomId(file.path, 'peek')}
              <li class="cg-low-row" class:open={peek} data-guide-path={file.path}>
                <div class="cg-low-row-head">
                  <button
                    type="button"
                    class="cg-low-toggle"
                    data-guide-focus
                    aria-expanded={peek}
                    aria-controls={peekId}
                    onclick={() => (lowPeek = { ...lowPeek, [file.path]: !peek })}
                  >
                    <span class="cg-tag">{categoryLabel(file.category)}</span>
                    <span class="cg-low-name">{parts.name}</span>
                    {#if parts.dir}<span class="cg-dir">{parts.dir}</span>{/if}
                    {#if file.reason}<span class="cg-low-reason">{file.reason}</span>{/if}
                  </button>
                  {@render delta(file.additions, file.deletions)}
                  <button
                    type="button"
                    class="cg-icon-btn"
                    onclick={() => onOpenInDiff(file.path)}
                    aria-label={`Open ${file.path} in Diff`}
                    title="Open in Diff"
                  >
                    <ArrowUpRight size={12} />
                  </button>
                </div>
                {#if peek}
                  <div id={peekId} class="cg-card-body cg-low-peek">
                    {#if parsed?.truncated}
                      {#if parsed.hunks.length > 0}
                        <DiffFileBody file={parsed} compact />
                      {/if}
                      {@render truncatedNotice(file.path)}
                    {:else if parsed}
                      <DiffFileBody file={parsed} compact />
                    {:else if guide.truncated}
                      {@render truncatedNotice(file.path)}
                    {:else}
                      <p class="cg-card-notice">No textual diff available for this file.</p>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </section>
    {/if}

    <p class="cg-keys" aria-hidden="true">
      <kbd>j</kbd><kbd>k</kbd> move · <kbd>v</kbd> reviewed · <kbd>↵</kbd> expand
    </p>
  {/if}
</div>

<style>
  .cg-root {
    --cg-warn: #d6a24a;
    --cg-warn-soft: rgba(214, 162, 74, 0.1);
    --cg-warn-border: rgba(214, 162, 74, 0.32);
    --cg-danger-soft: rgba(229, 72, 77, 0.1);
    --cg-danger-border: rgba(229, 72, 77, 0.34);
    --cg-add: #4cb782;
    --cg-del: #eb5757;
    container-type: inline-size;
    container-name: guide;
    display: flex;
    flex-direction: column;
    gap: 18px;
    color: var(--text-primary);
  }

  :global(:root[data-theme='light']) .cg-root {
    --cg-warn: #a76a00;
    --cg-warn-soft: rgba(196, 128, 0, 0.08);
    --cg-warn-border: rgba(196, 128, 0, 0.3);
    --cg-danger-soft: rgba(205, 43, 49, 0.07);
    --cg-danger-border: rgba(205, 43, 49, 0.28);
    --cg-add: #1a7f37;
    --cg-del: #cf222e;
  }

  /* Header & summary band */
  .cg-head {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cg-title {
    margin: 0;
    font-size: 18px;
    line-height: 1.3;
    font-weight: 600;
    letter-spacing: -0.012em;
    color: var(--text-strong);
  }

  .cg-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cg-scope {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .cg-pill {
    display: inline-flex;
    align-items: center;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    font-size: 10.5px;
    font-weight: 500;
    line-height: 1.5;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .cg-pill.ai {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .cg-pill.risk-high,
  .cg-pill.rev-costly {
    color: var(--cg-warn);
    border-color: var(--cg-warn-border);
  }

  .cg-pill.risk-very_high,
  .cg-pill.rev-one_way {
    color: var(--danger);
    border-color: var(--cg-danger-border);
  }

  .cg-loc {
    display: flex;
    align-items: baseline;
    gap: 4px;
    font-size: 13px;
  }

  .cg-loc .cg-delta {
    font-size: 13px;
    font-weight: 600;
  }

  .cg-star {
    padding: 0 3px;
    border-radius: 4px;
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-muted);
    cursor: pointer;
  }

  .cg-star:hover,
  .cg-star[aria-pressed='true'] {
    color: var(--text-primary);
  }

  .cg-raw-loc {
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .cg-summary {
    margin: 0;
    font-size: 13px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .cg-progress {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .cg-progress-track {
    flex: 1;
    height: 2px;
    border-radius: 2px;
    background: var(--border-medium);
    overflow: hidden;
  }

  .cg-progress-fill {
    height: 100%;
    background: var(--accent-color);
    transition: width 220ms ease;
  }

  .cg-progress-label {
    flex-shrink: 0;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .cg-tiers {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cg-tier-must_review {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .cg-dot {
    color: var(--text-muted);
    opacity: 0.7;
  }

  /* Delta */
  .cg-delta {
    display: inline-flex;
    gap: 4px;
    font-family: var(--font-mono);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .cg-add {
    color: var(--cg-add);
  }

  .cg-del {
    color: var(--cg-del);
  }

  /* Chapters */
  .cg-body {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0;
  }

  .cg-rail {
    display: none;
  }

  .cg-chapters {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
  }

  .cg-chapter {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    padding: 18px 0;
    border-top: 1px solid var(--border-subtle);
    scroll-margin-top: 8px;
  }

  .cg-chapter:first-child {
    border-top: none;
    padding-top: 4px;
  }


  .cg-narr {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .cg-index {
    font-family: var(--font-mono);
    font-size: 11px;
    letter-spacing: 0.02em;
    color: var(--text-muted);
  }

  .cg-index-tier {
    font-family: var(--font-sans);
    letter-spacing: 0;
  }

  .cg-ch-title {
    margin: 0;
    font-size: 15px;
    line-height: 1.35;
    font-weight: 600;
    color: var(--text-strong);
    outline: none;
  }

  .cg-chapter.quiet .cg-ch-title {
    font-size: 14px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .cg-ch-title:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
    border-radius: 3px;
  }

  .cg-indicators {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 11px;
  }

  .cg-ind {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--text-secondary);
  }

  .cg-ind-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }

  .cg-ind.risk-high,
  .cg-ind.rev-costly {
    color: var(--cg-warn);
  }

  .cg-ind.risk-very_high,
  .cg-ind.rev-one_way {
    color: var(--danger);
  }

  .cg-narrative {
    margin: 0;
    font-size: 13px;
    line-height: 1.55;
    color: var(--text-secondary);
  }

  .cg-narrative.clamped {
    display: -webkit-box;
    -webkit-line-clamp: 1;
    line-clamp: 1;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .cg-more {
    align-self: flex-start;
    margin-top: -4px;
    padding: 0;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cg-more:hover {
    color: var(--text-primary);
  }

  .cg-callout {
    display: flex;
    gap: 7px;
    padding: 7px 10px;
    border-left: 2px solid var(--border-medium);
    border-radius: 0 6px 6px 0;
    background: var(--bg-surface);
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .cg-callout > div {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .cg-callout-label {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .cg-callout.accent {
    border-left-color: var(--accent-color);
  }

  .cg-callout.warn {
    border-left-color: var(--cg-warn);
    background: var(--cg-warn-soft);
    color: var(--text-primary);
  }

  .cg-callout.warn :global(svg) {
    flex-shrink: 0;
    margin-top: 2px;
    color: var(--cg-warn);
  }

  .cg-callout.warn .cg-callout-label {
    color: var(--cg-warn);
  }

  /* File pills (wide layout only) */
  .cg-pills {
    list-style: none;
    margin: 2px 0 0;
    padding: 0;
    display: none;
    flex-direction: column;
    gap: 4px;
  }

  .cg-pill-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 4px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 6px;
    background: var(--bg-surface);
    text-align: left;
    font-size: 12px;
    transition: border-color 120ms ease, background 120ms ease;
  }

  .cg-pill-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .cg-pill-btn.active {
    border-color: var(--accent-border);
  }

  .cg-pill-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .cg-pill-btn.reviewed .cg-pill-name {
    color: var(--text-secondary);
  }

  .cg-pill-btn :global(.cg-file-icon) {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .cg-pill-name {
    flex-shrink: 0;
    max-width: 60%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-strong);
    font-weight: 500;
  }

  .cg-pill-dir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cg-pill-end {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .cg-pill-end :global(.cg-pill-check) {
    color: var(--accent-text);
  }

  /* Diff cards */
  .cg-cards {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }

  .cg-card {
    border: 1px solid var(--diff-border);
    border-radius: 8px;
    background: var(--diff-bg);
    overflow: hidden;
    scroll-margin-top: 12px;
    transition: opacity 140ms ease, border-color 120ms ease;
  }

  .cg-card.focused {
    border-color: var(--accent-border);
  }

  .cg-card.skim:not(:hover):not(:focus-within) {
    opacity: 0.86;
  }

  /* Reviewed cards recede via surface/border, not opacity, so muted text keeps its contrast. */
  .cg-card.reviewed {
    border-color: var(--border-subtle);
    background: var(--bg-surface);
  }

  .cg-card.reviewed .cg-card-head {
    background: transparent;
  }

  .cg-card.reviewed:hover,
  .cg-card.reviewed:focus-within {
    border-color: var(--diff-border);
  }

  .cg-card-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 4px 6px 4px 4px;
    background: var(--diff-header-bg);
  }

  .cg-card:not(.collapsed) .cg-card-head {
    border-bottom: 1px solid var(--diff-border);
  }

  .cg-card-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px;
    border-radius: 5px;
    text-align: left;
  }

  .cg-card-toggle:focus-visible,
  .cg-icon-btn:focus-visible,
  .cg-low-head:focus-visible,
  .cg-low-toggle:focus-visible,
  .cg-tick:focus-visible,
  .cg-star:focus-visible,
  .cg-more:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .cg-chevron {
    display: inline-flex;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .cg-card-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 1px;
  }

  .cg-card-path {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-size: 12px;
  }

  .cg-card-path :global(.cg-file-icon) {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .cg-name {
    flex-shrink: 0;
    max-width: 70%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    color: var(--text-strong);
  }

  .cg-card.reviewed .cg-name {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .cg-dir {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cg-card-reason {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cg-card-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .cg-reviewed {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    border: 1px solid var(--diff-border);
    border-radius: 5px;
    font-size: 11px;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
    transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .cg-reviewed:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .cg-reviewed.checked {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-strong);
  }

  .cg-reviewed:has(:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .cg-reviewed input {
    margin: 0;
    width: 12px;
    height: 12px;
    accent-color: var(--accent-color);
    cursor: pointer;
  }

  .cg-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .cg-icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .cg-card-notice {
    margin: 0;
    padding: 10px 12px;
    font-size: 11.5px;
    font-style: italic;
    color: var(--text-muted);
  }

  .cg-all-reviewed {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  /* Low priority band */
  .cg-low {
    border-top: 1px dashed var(--border-subtle);
    padding-top: 12px;
  }

  .cg-low-head {
    width: 100%;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    padding: 6px 4px;
    border-radius: 6px;
    text-align: left;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cg-low-head:hover {
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .cg-low-title {
    font-weight: 600;
    color: var(--text-secondary);
  }

  .cg-low-cats {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cg-low-list {
    list-style: none;
    margin: 4px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cg-low-summary {
    padding: 2px 6px 6px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .cg-low-row {
    border-radius: 6px;
  }

  .cg-low-row.open {
    background: var(--bg-surface);
  }

  .cg-low-row-head {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
    padding: 1px 4px;
  }

  .cg-low-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px;
    border-radius: 4px;
    text-align: left;
    font-size: 11.5px;
  }

  .cg-tag {
    flex-shrink: 0;
    padding: 0 5px;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    font-size: 10px;
    line-height: 1.6;
    color: var(--text-muted);
  }

  .cg-low-name {
    flex-shrink: 0;
    max-width: 45%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
  }

  .cg-low-reason {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--text-muted);
  }

  .cg-low-peek {
    margin: 2px 4px 6px;
    border: 1px solid var(--diff-border);
    border-radius: 6px;
    overflow: hidden;
  }

  /* Stale & truncation notices */
  .cg-stale {
    display: flex;
    align-items: center;
    gap: 5px;
    align-self: flex-start;
    max-width: 100%;
    padding: 3px 8px;
    border: 1px solid var(--cg-warn-border);
    border-radius: 999px;
    background: var(--cg-warn-soft);
    font-size: 11px;
    color: var(--text-primary);
  }

  .cg-stale :global(svg) {
    flex-shrink: 0;
    color: var(--cg-warn);
  }

  .cg-truncated {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    padding: 8px 12px;
    border-top: 1px solid var(--cg-warn-border);
    background: var(--cg-warn-soft);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .cg-truncated > :global(svg) {
    flex-shrink: 0;
    color: var(--cg-warn);
  }

  .cg-truncated-text {
    flex: 1 1 180px;
    min-width: 0;
  }

  .cg-truncated-actions {
    display: inline-flex;
    gap: 4px;
  }

  .cg-text-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 6px;
    border-radius: 5px;
    font-size: 11px;
    font-weight: 500;
    color: var(--accent-text);
    white-space: nowrap;
  }

  .cg-text-btn:hover {
    background: var(--bg-surface-hover);
  }

  .cg-text-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  /* Empty state */
  .cg-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 36px 16px;
    text-align: center;
    color: var(--text-muted);
  }

  .cg-empty-title {
    margin: 4px 0 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .cg-empty-sub {
    margin: 0;
    font-size: 12px;
  }

  .cg-keys {
    margin: 0;
    font-size: 10.5px;
    color: var(--text-muted);
    text-align: center;
  }

  .cg-keys kbd {
    display: inline-block;
    min-width: 14px;
    margin: 0 1px;
    padding: 0 3px;
    border: 1px solid var(--border-subtle);
    border-radius: 3px;
    font-family: var(--font-mono);
    font-size: 10px;
    line-height: 1.4;
  }

  @container guide (max-width: 420px) {
    .cg-reviewed-text {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
    }

    .cg-card-actions .cg-delta {
      display: none;
    }
  }

  /* Wide drawer: Linear's paired editorial walkthrough */
  @container guide (min-width: 680px) {
    .cg-body {
      grid-template-columns: 18px minmax(0, 1fr);
      column-gap: 14px;
    }

    .cg-rail {
      display: block;
      position: sticky;
      top: 4px;
      align-self: start;
      padding-top: 8px;
    }

    .cg-rail ol {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .cg-tick {
      display: block;
      width: 18px;
      height: 10px;
      padding: 0;
      border-radius: 2px;
      position: relative;
    }

    .cg-tick::before {
      content: '';
      position: absolute;
      left: 0;
      top: 4px;
      width: 8px;
      height: 2px;
      border-radius: 1px;
      background: var(--border-medium);
      transition: width 160ms ease, background 160ms ease;
    }

    .cg-tick.quiet::before {
      opacity: 0.6;
    }

    .cg-tick:hover::before {
      background: var(--text-secondary);
    }

    .cg-tick.active::before {
      width: 16px;
      background: var(--text-strong);
      opacity: 1;
    }

    .cg-chapter {
      grid-template-columns: minmax(0, 36%) minmax(0, 1fr);
      column-gap: 22px;
      padding: 24px 0;
    }

    .cg-narr {
      position: sticky;
      top: 8px;
      align-self: start;
    }

    .cg-pills {
      display: flex;
    }
  }
</style>
