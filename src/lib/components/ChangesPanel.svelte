<script lang="ts">
  import { onMount } from 'svelte';
  import { GitBranch, Paperclip, RefreshCw, SlidersHorizontal, Sparkles } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import {
    CHANGE_GUIDE_SCOPES,
    buildFileMetaIndex,
    formatCount,
    guideFiles,
    type ChangesView,
    type GuideDisplayOptions
  } from '../changeGuide';
  import ChangeGuideView from './ChangeGuideView.svelte';
  import GitDiffView from './GitDiffView.svelte';

  const VIEWS: { id: ChangesView; label: string }[] = [
    { id: 'guide', label: 'Guide' },
    { id: 'diff', label: 'Diff' }
  ];

  const DISPLAY_OPTIONS: { key: keyof GuideDisplayOptions; label: string; hint: string }[] = [
    { key: 'minimizeTests', label: 'Minimize tests', hint: 'Collapse test files until opened' },
    { key: 'hideReviewed', label: 'Hide reviewed', hint: 'Remove reviewed files from chapters' },
    {
      key: 'showLowPriorityInline',
      label: 'Show low-priority inline',
      hint: 'Open the Low Priority band by default'
    }
  ];

  let viewTablistEl = $state<HTMLDivElement | null>(null);
  let optionsBtnEl = $state<HTMLButtonElement | null>(null);
  let optionsPopoverEl = $state<HTMLDivElement | null>(null);
  let optionsOpen = $state(false);

  const guide = $derived(store.activeChangeGuide);
  const diff = $derived(store.activeGitDiff);
  const view = $derived(store.changesView);
  const busy = $derived(store.loadingChangeGuide || store.loadingGitDiff);
  const guideReady = $derived(Boolean(guide?.available));
  const guideHasFiles = $derived(guideReady && guideFiles(guide).length > 0);
  const fileMeta = $derived(guideReady ? buildFileMetaIndex(guide) : undefined);
  const diffSource = $derived(
    guideReady && guide
      ? { rawDiff: guide.raw_diff, files: guideFiles(guide), truncated: guide.truncated }
      : diff?.available
        ? { rawDiff: diff.raw_diff, files: diff.files, truncated: diff.truncated }
        : null
  );
  const canAttach = $derived(Boolean(diff?.available && diff.files.length > 0));
  const branchLabel = $derived(guide?.branch || diff?.branch || 'No active git repo');
  const liveMessage = $derived(
    store.generatingChangeGuide
      ? 'Generating AI guide…'
      : store.loadingChangeGuide
        ? 'Loading change guide…'
        : guide?.available
          ? `${guide.source === 'ai' ? 'AI guide' : 'Instant guide'} ready`
          : ''
  );

  onMount(() => {
    if (!store.diffFocusPath) store.changesView = 'guide';
  });

  $effect(() => {
    if (store.activeChatId && !store.activeChangeGuide && !store.loadingChangeGuide) {
      void store.refreshActiveGuide();
    }
  });

  $effect(() => {
    if (!optionsOpen) return;
    const onPointerDown = (e: PointerEvent) => {
      const target = e.target instanceof Node ? e.target : null;
      if (optionsPopoverEl?.contains(target) || optionsBtnEl?.contains(target)) return;
      optionsOpen = false;
    };
    const onKeydown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      e.stopPropagation();
      optionsOpen = false;
      optionsBtnEl?.focus();
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeydown, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeydown, true);
    };
  });

  function selectView(next: ChangesView) {
    store.changesView = next;
    if (next === 'guide') store.diffFocusPath = null;
  }

  function handleViewKeydown(e: KeyboardEvent, idx: number) {
    let next = idx;
    if (e.key === 'ArrowRight') next = (idx + 1) % VIEWS.length;
    else if (e.key === 'ArrowLeft') next = (idx - 1 + VIEWS.length) % VIEWS.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = VIEWS.length - 1;
    else return;
    e.preventDefault();
    selectView(VIEWS[next].id);
    viewTablistEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus();
  }

  function refresh() {
    void store.refreshActiveDiff();
  }

  function attachGitDiff() {
    const current = store.activeGitDiff;
    if (!current || !current.available) return;
    const branch = current.branch || 'working-tree';
    store.attachContextItem({
      id: `diff:${branch}:${current.files.length}`,
      kind: 'diff',
      ref_id: branch,
      title: `Git diff (${branch})`,
      subtitle: `${current.files.length} changed ${current.files.length === 1 ? 'file' : 'files'}`,
      url: null,
      snippet: `${current.summary}\n\n${current.raw_diff.slice(0, 6000)}`,
      metadata: { branch, file_count: current.files.length }
    });
  }
</script>

<div class="changes-panel">
  <div class="cp-toolbar">
    <div class="cp-row">
      <div
        bind:this={viewTablistEl}
        class="cp-segment"
        role="tablist"
        aria-label="Changes view"
      >
        {#each VIEWS as option, idx (option.id)}
          {@const selected = view === option.id}
          <button
            type="button"
            role="tab"
            id={`changes-tab-${option.id}`}
            aria-selected={selected}
            aria-controls={`changes-panel-${option.id}`}
            tabindex={selected ? 0 : -1}
            class="cp-seg-btn"
            class:active={selected}
            onclick={() => selectView(option.id)}
            onkeydown={(e) => handleViewKeydown(e, idx)}
          >
            {option.label}
          </button>
        {/each}
      </div>

      <div class="cp-actions">
        <div class="cp-options-wrap">
          <button
            bind:this={optionsBtnEl}
            type="button"
            class="cp-icon-btn"
            class:active={optionsOpen}
            aria-haspopup="dialog"
            aria-expanded={optionsOpen}
            aria-controls="changes-display-options"
            aria-label="Display options"
            title="Display options"
            onclick={() => (optionsOpen = !optionsOpen)}
          >
            <SlidersHorizontal size={13} />
          </button>
          {#if optionsOpen}
            <div
              bind:this={optionsPopoverEl}
              id="changes-display-options"
              class="cp-popover"
              role="dialog"
              aria-label="Display options"
              tabindex="-1"
            >
              {#each DISPLAY_OPTIONS as option (option.key)}
                <label class="cp-option" title={option.hint}>
                  <input
                    type="checkbox"
                    checked={store.guideDisplayOptions[option.key]}
                    onchange={(e) =>
                      store.setGuideDisplayOption(option.key, e.currentTarget.checked)}
                  />
                  <span>{option.label}</span>
                </label>
              {/each}
            </div>
          {/if}
        </div>
        {#if canAttach}
          <button
            type="button"
            class="cp-btn"
            onclick={attachGitDiff}
            title="Attach git diff to chat"
          >
            <Paperclip size={12} />
            <span>Attach</span>
          </button>
        {/if}
        <button
          type="button"
          class="cp-icon-btn"
          class:spinning={busy}
          onclick={refresh}
          disabled={busy || !store.activeChatId}
          aria-label="Refresh changes"
          title="Refresh"
        >
          <RefreshCw size={13} />
        </button>
      </div>
    </div>

    <div class="cp-row">
      <div class="cp-scope" role="group" aria-label="Diff scope">
        {#each CHANGE_GUIDE_SCOPES as scope (scope.id)}
          <button
            type="button"
            class="cp-scope-btn"
            class:active={store.changeGuideScope === scope.id}
            aria-pressed={store.changeGuideScope === scope.id}
            title={scope.hint}
            disabled={!store.activeChatId}
            onclick={() => void store.refreshActiveGuide(scope.id)}
          >
            {scope.label}
          </button>
        {/each}
      </div>
      <button
        type="button"
        class="cp-btn cp-generate"
        class:loading={store.generatingChangeGuide}
        onclick={() => void store.generateActiveGuide()}
        disabled={!store.activeChatId ||
          store.generatingChangeGuide ||
          store.loadingChangeGuide ||
          !guideHasFiles}
        aria-busy={store.generatingChangeGuide}
        title={!guideHasFiles
          ? 'No changes to explain'
          : guide?.source === 'ai'
            ? 'Regenerate the AI guide'
            : 'Write narrative chapters with AI'}
      >
        <Sparkles size={12} />
        <span>
          {store.generatingChangeGuide
            ? 'Generating…'
            : guide?.source === 'ai'
              ? 'Regenerate'
              : 'Generate AI Guide'}
        </span>
      </button>
    </div>
    <p class="sr-only" aria-live="polite">{liveMessage}</p>
  </div>

  {#if !store.activeChatId}
    <p class="cp-empty">Open or start a chat to inspect its changes.</p>
  {:else if view === 'guide'}
    <div
      id="changes-panel-guide"
      role="tabpanel"
      aria-labelledby="changes-tab-guide"
      class="cp-panel"
      aria-busy={store.loadingChangeGuide}
    >
      {#if !guide}
        <div class="cp-skeleton" aria-hidden="true">
          <span class="sk sk-title"></span>
          <span class="sk sk-line"></span>
          <span class="sk sk-line short"></span>
        </div>
        <p class="sr-only">Loading change guide…</p>
      {:else if !guide.available}
        <div class="cp-error">
          <GitBranch size={18} aria-hidden="true" />
          <p>{guide.error || 'No git repository detected for this chat.'}</p>
          <button type="button" class="cp-btn" onclick={() => void store.refreshActiveGuide()}>
            Try again
          </button>
        </div>
      {:else}
        <ChangeGuideView
          {guide}
          reviewed={store.guideReviewedSet}
          options={store.guideDisplayOptions}
          onToggleReviewed={(path) => void store.toggleGuideFileReviewed(path)}
          onOpenInDiff={(path) => store.openFileInDiff(path)}
        />
        {#if guide.truncated}
          <p class="cp-muted">Diff output was truncated; some files may not show inline.</p>
        {/if}
      {/if}
    </div>
  {:else}
    <div
      id="changes-panel-diff"
      role="tabpanel"
      aria-labelledby="changes-tab-diff"
      class="cp-panel"
    >
      <div class="cp-diff-head">
        <span class="cp-branch">
          <GitBranch size={12} aria-hidden="true" />
          <span>{branchLabel}</span>
        </span>
        {#if guideReady && guide}
          <span class="cp-muted">
            {guideFiles(guide).length} files ·
            <span class="cp-add">+{formatCount(guide.stats.total_additions)}</span>
            <span class="cp-del">−{formatCount(guide.stats.total_deletions)}</span>
          </span>
        {:else if diff?.summary}
          <span class="cp-muted">{diff.summary}</span>
        {/if}
      </div>
      {#if store.loadingGitDiff && !diffSource}
        <p class="cp-empty">Loading git diff…</p>
      {:else if !diffSource}
        <p class="cp-empty">{diff?.error || guide?.error || 'No git repository detected for this chat.'}</p>
      {:else if diffSource.files.length === 0}
        <p class="cp-empty">Working tree is clean — no changes.</p>
      {:else}
        <GitDiffView
          rawDiff={diffSource.rawDiff}
          files={diffSource.files}
          reviewable
          {fileMeta}
          reviewedPaths={guideReady ? store.guideReviewedSet : undefined}
          onToggleReviewed={guideReady
            ? (path) => void store.toggleGuideFileReviewed(path)
            : undefined}
          focusFilePath={store.diffFocusPath}
          onFocusHandled={() => (store.diffFocusPath = null)}
        />
        {#if diffSource.truncated}
          <p class="cp-muted">Diff output was truncated for display.</p>
        {/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .changes-panel {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .cp-toolbar {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cp-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }

  .cp-segment,
  .cp-scope {
    display: inline-flex;
    padding: 2px;
    gap: 2px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    min-width: 0;
  }

  .cp-seg-btn,
  .cp-scope-btn {
    padding: 3px 10px;
    border-radius: 5px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
    transition: background 120ms ease, color 120ms ease;
  }

  .cp-scope-btn {
    padding: 2px 8px;
    font-size: 11px;
  }

  .cp-seg-btn:hover,
  .cp-scope-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .cp-seg-btn.active,
  .cp-scope-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    box-shadow: 0 0 0 1px var(--border-medium) inset;
  }

  .cp-seg-btn:focus-visible,
  .cp-scope-btn:focus-visible,
  .cp-icon-btn:focus-visible,
  .cp-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .cp-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .cp-icon-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .cp-icon-btn:hover:not(:disabled),
  .cp-icon-btn.active {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .cp-icon-btn:disabled {
    opacity: 0.5;
  }

  .cp-icon-btn.spinning :global(svg) {
    animation: cp-spin 900ms linear infinite;
  }

  .cp-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .cp-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .cp-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .cp-generate :global(svg) {
    color: var(--accent-color);
  }

  .cp-generate.loading :global(svg) {
    animation: cp-pulse 1.1s ease-in-out infinite;
  }

  .cp-options-wrap {
    position: relative;
  }

  .cp-popover {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 20;
    min-width: 210px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    border-radius: 9px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.28);
  }

  .cp-option {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .cp-option:hover {
    background: var(--bg-surface-hover);
  }

  .cp-option input {
    margin: 0;
    accent-color: var(--accent-color);
  }

  .cp-option:has(:focus-visible) {
    outline: 2px solid var(--accent-color);
    outline-offset: -1px;
  }

  .cp-panel {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .cp-diff-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-width: 0;
  }

  .cp-branch {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .cp-branch span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cp-muted {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .cp-add {
    color: #4cb782;
  }

  .cp-del {
    color: #eb5757;
  }

  :global(:root[data-theme='light']) .cp-add {
    color: #1a7f37;
  }

  :global(:root[data-theme='light']) .cp-del {
    color: #cf222e;
  }

  .cp-empty {
    margin: 12px 0;
    font-size: 12.5px;
    color: var(--text-muted);
    text-align: center;
  }

  .cp-error {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 28px 12px;
    color: var(--text-muted);
    text-align: center;
  }

  .cp-error p {
    margin: 0;
    font-size: 12.5px;
  }

  .cp-skeleton {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 4px 0;
  }

  .sk {
    display: block;
    height: 10px;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    animation: cp-pulse 1.4s ease-in-out infinite;
  }

  .sk-title {
    width: 60%;
    height: 16px;
  }

  .sk-line {
    width: 100%;
  }

  .sk-line.short {
    width: 70%;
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

  @keyframes cp-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @keyframes cp-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.45;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .cp-icon-btn.spinning :global(svg),
    .cp-generate.loading :global(svg),
    .sk {
      animation: none;
    }
  }
</style>
