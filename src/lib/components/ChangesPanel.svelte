<script module lang="ts">
  import type { ChangesView } from '../changeGuide';

  // The panel remounts on every drawer tab switch; remember Guide vs Diff per chat across that.
  const MAX_REMEMBERED_VIEWS = 100;
  const viewByChat = new Map<string, ChangesView>();

  function rememberView(chatId: string, view: ChangesView): void {
    viewByChat.delete(chatId);
    viewByChat.set(chatId, view);
    while (viewByChat.size > MAX_REMEMBERED_VIEWS) {
      const oldest = viewByChat.keys().next().value;
      if (oldest === undefined) break;
      viewByChat.delete(oldest);
    }
  }
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import {
    AlertTriangle,
    GitBranch,
    Paperclip,
    RefreshCw,
    Filter,
    SlidersHorizontal,
    Sparkles
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import {
    CHANGE_GUIDE_SCOPES,
    buildFileMetaIndex,
    formatCount,
    guideFiles,
    type GuideDisplayOptions
  } from '../changeGuide';
  import ChangeGuideView from './ChangeGuideView.svelte';
  import GitDiffView from './GitDiffView.svelte';
  import { matchesTurnFile } from '../turnDiffFilter';

  const ATTACH_SNIPPET_BYTES = 6000;
  const OPTIONS_POPOVER_ID = 'changes-display-options';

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
      ? {
          rawDiff: guide.raw_diff,
          files: guideFiles(guide),
          truncated: guide.truncated,
          scopeLabel:
            guide.scope === 'branch' && guide.base_ref ? `vs ${guide.base_ref}` : 'uncommitted'
        }
      : diff?.available
        ? {
            rawDiff: diff.raw_diff,
            files: diff.files,
            truncated: diff.truncated,
            scopeLabel: 'working tree'
          }
        : null
  );
  const turnFilter = $derived(
    store.diffTurnFilter && store.diffTurnFilter.chatId === store.activeChatId
      ? store.diffTurnFilter
      : null
  );
  const turnFiles = $derived(
    turnFilter && diffSource
      ? diffSource.files.filter((f) => matchesTurnFile(f.path, turnFilter.files))
      : []
  );
  const turnAdditions = $derived(turnFiles.reduce((sum, f) => sum + f.additions, 0));
  const turnDeletions = $derived(turnFiles.reduce((sum, f) => sum + f.deletions, 0));
  const canAttach = $derived(Boolean(diffSource && diffSource.files.length > 0));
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

  let viewChatId: string | null | undefined = undefined;

  $effect(() => {
    const chatId = store.activeChatId;
    untrack(() => {
      if (chatId === viewChatId) return;
      viewChatId = chatId;
      // An "Open in Diff", "Guide", or per-turn diff request already chose the view; don't override it.
      if (
        store.diffFocusPath ||
        store.diffTurnFilter?.chatId === chatId ||
        store.changesViewRequestedChatId === chatId
      ) {
        if (store.changesViewRequestedChatId === chatId) {
          store.changesViewRequestedChatId = null;
        }
        return;
      }
      store.changesView = (chatId && viewByChat.get(chatId)) || 'guide';
    });
  });

  $effect(() => {
    const current = store.changesView;
    untrack(() => {
      if (store.activeChatId) rememberView(store.activeChatId, current);
    });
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
    window.addEventListener('pointerdown', onPointerDown, true);
    // Shared LIFO stack: a modal opened above this popover takes Escape first.
    const unregister = untrack(() =>
      registerEscapeLayer(OPTIONS_POPOVER_ID, () => {
        optionsOpen = false;
        optionsBtnEl?.focus();
      })
    );
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      unregister();
    };
  });

  // Another popover or modal opening closes this one without pulling focus back behind it.
  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== OPTIONS_POPOVER_ID) optionsOpen = false;
    };
    window.addEventListener('clankers:close-popovers', onClosePopovers);
    return () => window.removeEventListener('clankers:close-popovers', onClosePopovers);
  });

  function toggleOptions() {
    optionsOpen = !optionsOpen;
    if (optionsOpen) {
      window.dispatchEvent(
        new CustomEvent('clankers:close-popovers', { detail: OPTIONS_POPOVER_ID })
      );
    }
  }

  function selectView(next: ChangesView) {
    store.changesView = next;
    if (next === 'guide') {
      store.diffFocusPath = null;
      // The guide always covers the whole change set, so a turn filter would only linger unseen.
      store.clearDiffTurnFilter();
    }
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

  // Attach exactly what the panel shows (guide scope when available), and say so when it's cut.
  function attachGitDiff() {
    const source = diffSource;
    if (!source || source.files.length === 0) return;
    const branch = guide?.branch || diff?.branch || 'working-tree';
    const fileCount = source.files.length;
    const additions = source.files.reduce((sum, f) => sum + f.additions, 0);
    const deletions = source.files.reduce((sum, f) => sum + f.deletions, 0);
    const sliced = source.rawDiff.length > ATTACH_SNIPPET_BYTES;
    const cut = sliced || source.truncated;
    const summary = `${fileCount} ${fileCount === 1 ? 'file' : 'files'} changed (${source.scopeLabel}), +${additions} −${deletions}`;
    const sliceNote = sliced
      ? `\n\n[Diff cut to the first 6 KB of ${Math.ceil(source.rawDiff.length / 1024)} KB${source.truncated ? '; the source diff was also truncated at 200 KB' : ''}]`
      : source.truncated
        ? '\n\n[Source diff was truncated at 200 KB]'
        : '';
    store.attachContextItem({
      // Stable id + ref_id so re-attaching replaces the previous diff instead of stacking.
      id: `diff:${branch}`,
      kind: 'diff',
      ref_id: branch,
      title: `Git diff (${branch}, ${source.scopeLabel})`,
      subtitle: `${fileCount} changed ${fileCount === 1 ? 'file' : 'files'}${sliced ? ' (first 6 KB)' : ''}`,
      url: null,
      snippet: `${summary}\n\n${source.rawDiff.slice(0, ATTACH_SNIPPET_BYTES)}${sliceNote}`,
      metadata: {
        branch,
        scope: source.scopeLabel,
        file_count: fileCount,
        truncated: cut
      }
    });
  }

  async function copyPath(path: string) {
    try {
      if (window.clankers?.copyText) await window.clankers.copyText(path);
      else await navigator.clipboard.writeText(path);
      store.showToast('Path copied');
    } catch (e) {
      const reason = e instanceof Error && e.message ? `: ${e.message}` : '';
      store.showToast(`Couldn't copy path${reason}`, { variant: 'error' });
    }
  }
</script>

<div class="changes-panel">
  {#if turnFilter}
    <div class="cp-turn-filter" role="region" aria-label="Turn diff filter">
      <Filter size={12} aria-hidden="true" />
      <span class="cp-turn-label" aria-live="polite">
        Filtered to {turnFilter.label || 'turn'} ·
        {turnFiles.length} {turnFiles.length === 1 ? 'file' : 'files'}
      </span>
      <button type="button" class="cp-btn" onclick={() => store.clearDiffTurnFilter()}>
        Show all changes
      </button>
    </div>
  {/if}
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
            aria-controls={OPTIONS_POPOVER_ID}
            aria-label="Display options"
            title="Display options"
            onclick={toggleOptions}
          >
            <SlidersHorizontal size={13} />
          </button>
          {#if optionsOpen}
            <div
              bind:this={optionsPopoverEl}
              id={OPTIONS_POPOVER_ID}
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
            title={`Attach the ${diffSource?.scopeLabel ?? ''} diff shown here to chat`}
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
    {#if store.activeChatId && diffSource?.truncated}
      <p class="cp-truncated" role="status">
        <AlertTriangle size={12} aria-hidden="true" />
        <span>Diff exceeds the 200 KB display limit — later files show a truncated notice.</span>
      </p>
    {/if}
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
          refreshError={store.changeGuideRefreshError}
          onRetry={() => void store.refreshActiveGuide()}
          repoRoot={diff?.repo_root ?? null}
          onCopyPath={(path) => void copyPath(path)}
        />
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
        {#if turnFilter}
          <span class="cp-muted">
            {turnFiles.length} of {diffSource?.files.length ?? 0} files ·
            <span class="cp-add">+{formatCount(turnAdditions)}</span>
            <span class="cp-del">−{formatCount(turnDeletions)}</span>
          </span>
        {:else if guideReady && guide}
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
      {:else if turnFilter && turnFiles.length === 0}
        <div class="cp-turn-empty" role="status">
          <p>
            None of the {turnFilter.files.length}
            {turnFilter.files.length === 1 ? 'file' : 'files'} this turn touched
            {turnFilter.files.length === 1 ? 'has' : 'have'} uncommitted changes. They may already be
            committed or reverted.
          </p>
          <button type="button" class="cp-btn" onclick={() => store.clearDiffTurnFilter()}>
            Show all changes
          </button>
        </div>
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
          truncated={diffSource.truncated}
          pathFilter={turnFilter?.files ?? null}
        />
      {/if}
    </div>
  {/if}
</div>

<style>
  .cp-turn-filter {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px 6px 10px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 12px;
    min-width: 0;
  }

  .cp-turn-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-primary);
  }

  .cp-turn-empty {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
    padding: 16px 4px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .cp-turn-empty p {
    margin: 0;
  }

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

  /* Wraps the actions under the view switcher in a narrow drawer instead of overlapping it. */
  .cp-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 8px;
    min-width: 0;
  }

  .cp-row > .cp-segment,
  .cp-row > .cp-scope {
    flex-shrink: 0;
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
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .cp-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    margin-left: auto;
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
    color: var(--accent-text);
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
    outline: 2px solid var(--focus-ring);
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
    color: var(--success);
  }

  .cp-del {
    color: var(--diff-del-sign);
  }

  .cp-truncated {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    padding: 5px 9px;
    border: 1px solid var(--warning-border);
    border-radius: 7px;
    background: var(--warning-soft);
    font-size: 11.5px;
    color: var(--text-primary);
  }

  .cp-truncated :global(svg) {
    flex-shrink: 0;
    color: var(--warning);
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
