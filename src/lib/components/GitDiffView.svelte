<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { ChevronDown, ChevronRight, Copy, Check, FileCode2 } from 'lucide-svelte';
  import { computeDiffStatBlocks, parseUnifiedDiff, type ParsedDiffFile } from '../diff';
  import {
    DIFF_TIER_FILTERS,
    filterParsedFilesByTier,
    parsedFileKey,
    tierLabel,
    type DiffTierFilter
  } from '../changeGuide';
  import DiffFileBody from './DiffFileBody.svelte';
  import type { ChangeGuideFile, GitDiffFile } from '../types';

  interface Props {
    rawDiff: string;
    files?: GitDiffFile[];
    compact?: boolean;
    maxHeight?: string;
    reviewable?: boolean;
    /** Guide classification per path; enables tier filter and low-priority muting. */
    fileMeta?: Record<string, ChangeGuideFile>;
    /** Externally owned reviewed state (e.g. persisted guide state). */
    reviewedPaths?: Set<string>;
    onToggleReviewed?: (path: string) => void;
    /** Path to expand, scroll to and focus; the parent should clear it in `onFocusHandled`. */
    focusFilePath?: string | null;
    onFocusHandled?: () => void;
  }

  let {
    rawDiff,
    files = [],
    compact = false,
    maxHeight = '',
    reviewable = false,
    fileMeta,
    reviewedPaths,
    onToggleReviewed,
    focusFilePath = null,
    onFocusHandled
  }: Props = $props();

  const parsedFiles = $derived(parseUnifiedDiff(rawDiff, files));
  const hasMeta = $derived(Boolean(fileMeta) && Object.keys(fileMeta ?? {}).length > 0);
  const showReviewToggle = $derived(reviewable || Boolean(onToggleReviewed));

  let tierFilter = $state<DiffTierFilter>('all');
  let rootEl = $state<HTMLDivElement | null>(null);

  let collapsedIds = $state<Record<string, boolean>>({});
  let reviewedKeys = $state<Record<string, boolean>>({});
  let copiedPath = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  const reviewedSet = $derived(
    reviewedPaths ??
      new Set(
        Object.entries(reviewedKeys)
          .filter(([, v]) => v)
          .map(([k]) => k)
      )
  );

  const visibleFiles = $derived(
    hasMeta && fileMeta
      ? filterParsedFilesByTier(parsedFiles, fileMeta, tierFilter, reviewedSet)
      : parsedFiles
  );
  const hiddenCount = $derived(parsedFiles.length - visibleFiles.length);

  function metaFor(file: ParsedDiffFile): ChangeGuideFile | undefined {
    if (!fileMeta) return undefined;
    return fileMeta[parsedFileKey(file)] ?? fileMeta[file.oldPath];
  }

  function isReviewed(file: ParsedDiffFile): boolean {
    return reviewedSet.has(parsedFileKey(file));
  }

  function toggleReviewed(file: ParsedDiffFile) {
    const key = parsedFileKey(file);
    const nextReviewed = !isReviewed(file);
    if (onToggleReviewed) {
      onToggleReviewed(key);
    } else {
      reviewedKeys = { ...reviewedKeys, [key]: nextReviewed };
    }
    collapsedIds = { ...collapsedIds, [file.id]: nextReviewed };
  }

  function defaultCollapsed(file: ParsedDiffFile): boolean {
    const meta = metaFor(file);
    if (!meta) return false;
    if (meta.tier === 'low_priority') return true;
    return meta.tier === 'skim' && isReviewed(file);
  }

  function isCollapsed(file: ParsedDiffFile): boolean {
    return collapsedIds[file.id] ?? defaultCollapsed(file);
  }

  function toggleFile(file: ParsedDiffFile) {
    collapsedIds = { ...collapsedIds, [file.id]: !isCollapsed(file) };
  }

  $effect(() => {
    const path = focusFilePath;
    if (!path) return;
    const target = parsedFiles.find((f) => f.newPath === path || f.oldPath === path || f.displayPath === path);
    if (!target) return;
    untrack(() => {
      if (!visibleFiles.includes(target)) tierFilter = 'all';
      collapsedIds = { ...collapsedIds, [target.id]: false };
      // One-shot request: once consumed, later re-parses (e.g. a Reviewed toggle) must not re-expand or re-scroll.
      onFocusHandled?.();
    });
    void tick().then(() => {
      const card = rootEl?.querySelector<HTMLElement>(`[data-diff-file-id="${CSS.escape(target.id)}"]`);
      card?.scrollIntoView({ block: 'start', behavior: 'smooth' });
      card?.querySelector<HTMLButtonElement>('.gh-file-toggle')?.focus({ preventScroll: true });
    });
  });

  function splitDirAndName(path: string): { dir: string; name: string } {
    const idx = path.lastIndexOf('/');
    if (idx === -1) return { dir: '', name: path };
    return {
      dir: path.slice(0, idx + 1),
      name: path.slice(idx + 1)
    };
  }

  function statusBadge(file: ParsedDiffFile): { label: string; kind: string } | null {
    if (file.status === '??' || file.status === '?') {
      return { label: 'Untracked', kind: 'add' };
    }
    if (file.isNew || file.status === 'A') {
      return { label: 'Added', kind: 'add' };
    }
    if (file.isDeleted || file.status === 'D') {
      return { label: 'Deleted', kind: 'del' };
    }
    if (file.isRenamed || file.status === 'R') {
      return { label: 'Renamed', kind: 'ren' };
    }
    return null;
  }

  async function copyFilePath(path: string, event: MouseEvent) {
    event.stopPropagation();
    try {
      await navigator.clipboard.writeText(path);
      copiedPath = path;
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copiedPath = null;
      }, 1400);
    } catch {
      // Clipboard may be unavailable in restricted contexts
    }
  }
</script>

<div
  bind:this={rootEl}
  class="gh-diff-root"
  class:compact
  style={maxHeight ? `max-height: ${maxHeight}; overflow-y: auto;` : undefined}
>
  {#if hasMeta}
    <div class="gh-filter-bar">
      <div class="gh-filter-group" role="group" aria-label="Filter files by review priority">
        {#each DIFF_TIER_FILTERS as option (option.id)}
          <button
            type="button"
            class="gh-filter-btn"
            class:active={tierFilter === option.id}
            aria-pressed={tierFilter === option.id}
            title={option.hint}
            onclick={() => (tierFilter = option.id)}
          >
            {option.label}
          </button>
        {/each}
      </div>
      {#if hiddenCount > 0}
        <span class="gh-filter-hidden" aria-live="polite">{hiddenCount} hidden</span>
      {/if}
    </div>
    {#if visibleFiles.length === 0}
      <p class="gh-filter-empty">Nothing left to review here. Switch to <strong>All</strong> to see every file.</p>
    {/if}
  {/if}

  {#each visibleFiles as file (file.id)}
    {@const collapsed = isCollapsed(file)}
    {@const reviewed = showReviewToggle && isReviewed(file)}
    {@const meta = metaFor(file)}
    {@const quiet = meta?.tier === 'low_priority'}
    {@const badge = statusBadge(file)}
    {@const blocks = computeDiffStatBlocks(file.additions, file.deletions)}
    {@const parts = splitDirAndName(file.displayPath)}
    <section
      class="gh-file-card"
      class:reviewed
      class:collapsed
      class:quiet
      class:skim={meta?.tier === 'skim'}
      data-diff-file-id={file.id}
      aria-label={`Diff for ${file.displayPath}`}
    >
      <header class="gh-file-header" class:collapsed>
        <button
          type="button"
          class="gh-file-toggle"
          aria-expanded={!collapsed}
          aria-controls={`${file.id}-body`}
          aria-label={collapsed
            ? `Expand diff for ${file.displayPath}`
            : `Collapse diff for ${file.displayPath}`}
          onclick={() => toggleFile(file)}
        >
          <span class="gh-chevron" aria-hidden="true">
            {#if collapsed}
              <ChevronRight size={13} />
            {:else}
              <ChevronDown size={13} />
            {/if}
          </span>
          <span class="gh-file-icon" aria-hidden="true">
            <FileCode2 size={13} />
          </span>
          <span class="gh-file-path selectable" title={file.displayPath}>
            {#if parts.dir}<span class="gh-file-dir">{parts.dir}</span>{/if}<span
              class="gh-file-name">{parts.name}</span
            >
          </span>
          {#if badge}
            <span class={`gh-status-pill ${badge.kind}`}>{badge.label}</span>
          {/if}
          {#if meta && meta.tier !== 'must_review'}
            <span class="gh-tier-hint" title={meta.reason || tierLabel(meta.tier)}>
              {tierLabel(meta.tier)}{#if meta.reason}<span class="gh-tier-reason">&nbsp;· {meta.reason}</span>{/if}
            </span>
          {/if}
        </button>

        <div class="gh-file-meta">
          {#if file.additions > 0 || file.deletions > 0}
            <span
              class="gh-diffstat"
              aria-label={`${file.additions} additions, ${file.deletions} deletions`}
            >
              {#if file.additions > 0}
                <span class="gh-stat-add">+{file.additions}</span>
              {/if}
              {#if file.deletions > 0}
                <span class="gh-stat-del">−{file.deletions}</span>
              {/if}
              <span class="gh-stat-blocks" aria-hidden="true">
                {#each blocks as block}
                  <span class={`gh-stat-block ${block}`}></span>
                {/each}
              </span>
            </span>
          {/if}

          {#if showReviewToggle}
            <label
              class="gh-reviewed-toggle"
              class:checked={reviewed}
              title={reviewed ? 'Marked as reviewed' : 'Mark file as reviewed'}
            >
              <input
                type="checkbox"
                class="gh-reviewed-checkbox"
                checked={reviewed}
                onchange={() => toggleReviewed(file)}
                aria-label={`Mark ${file.displayPath} as reviewed`}
              />
              <span>Reviewed</span>
            </label>
          {/if}

          <button
            type="button"
            class="gh-copy-btn"
            onclick={(e) => void copyFilePath(file.newPath || file.displayPath, e)}
            aria-label={`Copy path ${file.displayPath}`}
            title="Copy file path"
          >
            {#if copiedPath === (file.newPath || file.displayPath)}
              <Check size={12} />
            {:else}
              <Copy size={12} />
            {/if}
          </button>
        </div>
      </header>

      {#if !collapsed}
        <div id={`${file.id}-body`} class="gh-file-body">
          <DiffFileBody {file} {compact} />
        </div>
      {/if}
    </section>
  {/each}
</div>

<style>
  .gh-diff-root {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .gh-diff-root.compact {
    gap: 6px;
  }

  .gh-filter-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .gh-filter-group {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .gh-filter-btn {
    padding: 3px 8px;
    border-radius: 5px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 120ms ease, color 120ms ease;
  }

  .gh-filter-btn:hover {
    color: var(--text-primary);
  }

  .gh-filter-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    box-shadow: 0 0 0 1px var(--border-medium) inset;
  }

  .gh-filter-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .gh-filter-hidden {
    font-size: 11px;
    color: var(--text-muted);
  }

  .gh-filter-empty {
    margin: 8px 0;
    font-size: 12px;
    color: var(--text-muted);
    text-align: center;
  }

  /* Low-priority files read as tertiary until the reviewer reaches for them. */
  .gh-file-card.quiet {
    opacity: 0.66;
    border-style: dashed;
    transition: opacity 140ms ease;
  }

  .gh-file-card.skim:not(:hover):not(:focus-within) {
    opacity: 0.86;
  }

  .gh-file-card.quiet:hover,
  .gh-file-card.quiet:focus-within,
  .gh-file-card.quiet:not(.collapsed) {
    opacity: 1;
  }

  .gh-tier-hint {
    flex-shrink: 1;
    min-width: 0;
    font-size: 10.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .gh-tier-reason {
    color: var(--text-muted);
  }

  .gh-file-card {
    border: 1px solid var(--diff-border);
    border-radius: 8px;
    background: var(--diff-bg);
    overflow: hidden;
  }

  .gh-file-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    background: var(--diff-header-bg);
    border-bottom: 1px solid var(--diff-border);
    min-height: 32px;
  }

  .gh-file-header.collapsed {
    border-bottom-color: transparent;
  }

  .gh-file-card.reviewed .gh-file-header {
    opacity: 0.78;
  }

  .gh-file-card.reviewed .gh-file-header:hover {
    opacity: 1;
  }

  .gh-file-toggle {
    display: flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    flex: 1;
    text-align: left;
    color: var(--text-primary);
    border-radius: 4px;
    padding: 1px 2px;
  }

  .gh-file-toggle:hover {
    color: var(--text-strong);
  }

  .gh-file-toggle:focus-visible,
  .gh-copy-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .gh-chevron,
  .gh-file-icon {
    display: inline-flex;
    align-items: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .gh-file-path {
    font-family: var(--font-mono);
    font-size: 11.5px;
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .gh-file-dir {
    color: var(--text-secondary);
  }

  .gh-file-name {
    color: var(--text-strong);
    font-weight: 600;
  }

  .gh-status-pill {
    flex-shrink: 0;
    font-size: 10px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 999px;
    line-height: 1.3;
    letter-spacing: 0.01em;
  }

  .gh-status-pill.add {
    background: rgba(46, 160, 67, 0.18);
    color: #56d364;
  }

  .gh-status-pill.del {
    background: rgba(248, 81, 73, 0.18);
    color: #ff7b72;
  }

  .gh-status-pill.ren {
    background: rgba(56, 139, 253, 0.18);
    color: #79c0ff;
  }

  .gh-file-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .gh-diffstat {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
  }

  .gh-stat-add {
    color: #3fb950;
  }

  .gh-stat-del {
    color: #f85149;
  }

  .gh-stat-blocks {
    display: inline-flex;
    align-items: center;
    gap: 1.5px;
    margin-left: 2px;
  }

  .gh-stat-block {
    width: 6px;
    height: 6px;
    border-radius: 1.5px;
  }

  .gh-stat-block.add {
    background: #3fb950;
  }

  .gh-stat-block.del {
    background: #f85149;
  }

  .gh-stat-block.neutral {
    background: rgba(255, 255, 255, 0.14);
  }

  .gh-reviewed-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 6px;
    border-radius: 5px;
    border: 1px solid var(--diff-border);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    line-height: 1.2;
    cursor: pointer;
    user-select: none;
    transition: background 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .gh-reviewed-toggle:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .gh-reviewed-toggle.checked {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-strong);
  }

  .gh-reviewed-toggle:has(:focus-visible) {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .gh-reviewed-checkbox {
    margin: 0;
    width: 12px;
    height: 12px;
    accent-color: var(--accent-color);
    cursor: pointer;
  }

  .gh-copy-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--text-secondary);
    transition: background 120ms ease, color 120ms ease;
  }

  .gh-copy-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  /* Light theme overrides */
  :global(:root[data-theme='light']) .gh-stat-add {
    color: #1a7f37;
  }

  :global(:root[data-theme='light']) .gh-stat-del {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) .gh-stat-block.add {
    background: #1a7f37;
  }

  :global(:root[data-theme='light']) .gh-stat-block.del {
    background: #cf222e;
  }

  :global(:root[data-theme='light']) .gh-stat-block.neutral {
    background: rgba(0, 0, 0, 0.12);
  }

  :global(:root[data-theme='light']) .gh-status-pill.add {
    background: #dafbe1;
    color: #116329;
  }

  :global(:root[data-theme='light']) .gh-status-pill.del {
    background: #ffebe9;
    color: #a40e26;
  }

  :global(:root[data-theme='light']) .gh-status-pill.ren {
    background: #ddf4ff;
    color: #0550ae;
  }


</style>
