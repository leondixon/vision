<script lang="ts">
  import { untrack } from 'svelte';
  import {
    Folder,
    GitBranch,
    GitFork,
    Check,
    ChevronDown,
    Copy,
    LoaderCircle,
    TriangleAlert
  } from 'lucide-svelte';
  import { filterBranches } from '../gitBranches';
  import { listenOutsideClick } from '../outsideClick';
  import { registerEscapeLayer } from '../escapeStack';
  import { computeFloatingPosition } from '../floating';
  import { store } from '../stores/app.svelte';

  let open = $state(false);
  let search = $state('');
  let switching = $state(false);
  /** Branch the user clicked; drives the row spinner while checkout runs. */
  let switchingTo = $state<string | null>(null);
  /** Branch awaiting "Switch anyway" because the working tree has uncommitted files. */
  let confirmBranch = $state<string | null>(null);
  let confirmCancelEl = $state<HTMLButtonElement | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let listboxEl = $state<HTMLDivElement | null>(null);
  let popoverStyle = $state('');
  let highlightedIndex = $state(0);

  const instanceUid = Math.random().toString(36).slice(2, 8);
  const listboxId = `bpm-listbox-${instanceUid}`;
  const optionId = (idx: number) => `bpm-opt-${instanceUid}-${idx}`;

  const POPOVER_WIDTH = 300;
  const EDGE_PAD = 10;

  const OFFSET = 8;
  const FALLBACK_HEIGHT = 360;

  function updatePopoverPosition() {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));
    const height = popoverEl?.scrollHeight || FALLBACK_HEIGHT;
    const pos = computeFloatingPosition(
      rect,
      { width, height },
      { placement: 'top', offset: OFFSET, padding: EDGE_PAD }
    );
    // Anchor by `bottom` when above the trigger so filtering doesn't detach the popover from it.
    const vertical =
      pos.placement === 'top' ? `bottom: ${Math.round(vh - rect.top + OFFSET)}px` : `top: ${pos.top}px`;
    popoverStyle = `left: ${pos.left}px; width: ${Math.round(width)}px; ${vertical}; max-height: ${pos.maxHeight}px`;
  }

  const activeChat = $derived(store.activeChat);
  const activeProject = $derived(store.activeProject);
  const branchInfo = $derived(store.activeProjectBranches);
  const loading = $derived(store.activeProjectBranchesLoading);
  const branchError = $derived(store.branchError);
  const streaming = $derived(store.isActiveChatStreaming);
  const uncommittedCount = $derived(store.activeGitDiff?.files?.length ?? 0);
  const STREAMING_NOTICE = 'Wait for response to finish before switching branches';

  const isNewChat = $derived(!activeChat);
  const allBranches = $derived(branchInfo?.branches ?? []);
  const filteredBranches = $derived(filterBranches(allBranches, search));
  const showSearch = $derived(allBranches.length > 8);
  const activeDescendantId = $derived(
    filteredBranches.length > 0 && highlightedIndex < filteredBranches.length
      ? optionId(highlightedIndex)
      : undefined
  );

  $effect(() => {
    if (highlightedIndex >= filteredBranches.length) {
      highlightedIndex = Math.max(0, filteredBranches.length - 1);
    }
  });

  $effect(() => {
    if (!open || !activeDescendantId) return;
    document.getElementById(activeDescendantId)?.scrollIntoView({ block: 'nearest' });
  });

  const selectedBranch = $derived.by(() => {
    if (activeChat) {
      return activeChat.branch || store.activeGitDiff?.branch || null;
    }
    return (
      store.pendingBranch ||
      branchInfo?.current_branch ||
      activeProject?.default_branch ||
      allBranches[0]?.name ||
      null
    );
  });

  const isWorktreeMode = $derived(
    activeChat ? Boolean(activeChat.worktree_path) : store.pendingUseWorktree
  );

  const visible = $derived.by(() => {
    if (!activeProject) return false;
    if (activeChat) {
      return Boolean(
        activeChat.branch ||
          activeChat.worktree_path ||
          store.activeGitDiff?.branch ||
          branchInfo?.is_git_repo
      );
    }
    if (branchInfo) {
      return branchInfo.is_git_repo;
    }
    if (loading) {
      return Boolean(
        store.pendingBranch ||
          store.pendingUseWorktree ||
          activeProject.default_branch ||
          activeProject.default_use_worktree
      );
    }
    return false;
  });

  const triggerAriaLabel = $derived.by(() => {
    const branchLabel = selectedBranch || 'default branch';
    if (activeChat) {
      return activeChat.worktree_path
        ? `Branch: ${branchLabel}, isolated worktree`
        : `Branch: ${branchLabel}`;
    }
    return store.pendingUseWorktree
      ? `Branch: ${branchLabel}, work in a new worktree`
      : `Branch: ${branchLabel}`;
  });

  const triggerTitle = $derived.by(() => {
    if (activeChat?.worktree_path) {
      return `${selectedBranch || 'worktree'} · Worktree: ${activeChat.worktree_path}`;
    }
    if (!activeChat && store.pendingUseWorktree) {
      return `${selectedBranch || 'HEAD'} · Work in a new worktree`;
    }
    return selectedBranch ? `Branch: ${selectedBranch}` : 'Select branch';
  });

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== 'branch-picker' && open) {
        open = false;
      }
    };
    window.addEventListener('clankers:close-popovers', onClosePopovers);
    return () => window.removeEventListener('clankers:close-popovers', onClosePopovers);
  });

  $effect(() => {
    if (!open) return;
    return untrack(() =>
      registerEscapeLayer(`branch-picker-${instanceUid}`, () => {
        if (confirmBranch) {
          cancelConfirm();
          return false;
        }
        closeMenu(true);
      })
    );
  });

  function closeMenu(restoreFocus = false) {
    open = false;
    search = '';
    confirmBranch = null;
    if (restoreFocus) {
      requestAnimationFrame(() => triggerEl?.focus());
    }
  }

  function toggleMenu(e: MouseEvent) {
    e.stopPropagation();
    open = !open;
    if (open) {
      updatePopoverPosition();
      window.dispatchEvent(
        new CustomEvent('clankers:close-popovers', { detail: 'branch-picker' })
      );
      search = '';
      if (activeProject) {
        void store.refreshProjectBranches(activeProject.id);
      }
      const selectedIdx = filteredBranches.findIndex((b) => b.name === selectedBranch);
      highlightedIndex = selectedIdx >= 0 ? selectedIdx : 0;
      requestAnimationFrame(() => {
        updatePopoverPosition();
        if (showSearch && searchInputEl) {
          searchInputEl.focus();
        } else if (listboxEl && filteredBranches.length > 0) {
          listboxEl.focus();
        } else {
          popoverEl?.focus();
        }
      });
    }
  }

  $effect(() => {
    if (!open || !triggerEl) return;
    updatePopoverPosition();
    const onViewportChange = () => updatePopoverPosition();
    window.addEventListener('resize', onViewportChange);
    window.addEventListener('scroll', onViewportChange, true);
    return () => {
      window.removeEventListener('resize', onViewportChange);
      window.removeEventListener('scroll', onViewportChange, true);
    };
  });

  $effect(() => {
    if (!open) return;
    return listenOutsideClick(
      () => [popoverEl, triggerEl],
      () => closeMenu(false)
    );
  });

  async function selectBranch(name: string) {
    if (isNewChat) {
      void store.setPendingBranch(name);
      closeMenu(true);
      return;
    }
    if (switching || streaming) return;
    if (!activeChat?.worktree_path && selectedBranch === name) {
      closeMenu(true);
      return;
    }
    if (uncommittedCount > 0 && confirmBranch !== name) {
      confirmBranch = name;
      requestAnimationFrame(() => confirmCancelEl?.focus());
      return;
    }
    confirmBranch = null;
    switching = true;
    switchingTo = name;
    try {
      const ok = await store.switchActiveChatBranch(name);
      if (ok) closeMenu(true);
    } finally {
      switching = false;
      switchingTo = null;
    }
  }

  function cancelConfirm() {
    confirmBranch = null;
    requestAnimationFrame(() => {
      if (showSearch && searchInputEl) searchInputEl.focus();
      else if (listboxEl) listboxEl.focus();
      else popoverEl?.focus();
    });
  }

  function retryBranches() {
    if (activeProject) void store.refreshProjectBranches(activeProject.id);
  }

  async function handleWorktreeAction() {
    if (isNewChat) {
      void store.setPendingUseWorktree(!store.pendingUseWorktree);
      return;
    }
    if (switching) return;
    switching = true;
    try {
      const ok = await store.moveActiveChatToNewWorktree(selectedBranch);
      if (ok) closeMenu(true);
    } finally {
      switching = false;
    }
  }

  async function copyWorktreePath() {
    const p = activeChat?.worktree_path;
    if (!p) return;
    try {
      if (window.clankers?.copyText) {
        await window.clankers.copyText(p);
      } else if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(p);
      }
      store.showToast('Worktree path copied');
    } catch {
      store.showToast('Failed to copy path');
    }
  }

  // Shared by the combobox input and the listbox: focus stays put and
  // aria-activedescendant tracks the highlighted option.
  function handleListKeydown(e: KeyboardEvent) {
    const count = filteredBranches.length;
    if (count === 0) return;
    const inInput = e.currentTarget === searchInputEl;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      highlightedIndex = (highlightedIndex + 1) % count;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      highlightedIndex = (highlightedIndex - 1 + count) % count;
    } else if ((e.key === 'Home' || e.key === 'End') && (!inInput || e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      highlightedIndex = e.key === 'Home' ? 0 : count - 1;
    } else if (e.key === 'Enter' || (e.key === ' ' && !inInput)) {
      e.preventDefault();
      const branch = filteredBranches[highlightedIndex];
      if (branch) void selectBranch(branch.name);
    }
  }
</script>

{#if visible && activeProject}
  <div class="bpm-anchor">
    <button
      bind:this={triggerEl}
      type="button"
      class="bpm-trigger"
      class:open
      class:worktree-active={isWorktreeMode}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-label={triggerAriaLabel}
      title={triggerTitle}
      onclick={toggleMenu}
    >
      {#if activeChat?.worktree_path}
        <GitFork size={14} class="bpm-ico wt" />
      {:else}
        <GitBranch size={14} class="bpm-ico" />
      {/if}
      <span class="bpm-branch">{selectedBranch || 'HEAD'}</span>
      {#if isNewChat && store.pendingUseWorktree}
        <span class="bpm-wt-tag">· new worktree</span>
      {:else if activeChat?.worktree_path}
        <span class="bpm-wt-tag">· worktree</span>
      {/if}
      <ChevronDown size={12} class="bpm-caret" />
    </button>

    {#if open}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        bind:this={popoverEl}
        class="bpm-popover"
        style={popoverStyle}
        role="dialog"
        aria-label={`Branches for ${activeProject.name}`}
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
      >
        <div class="bpm-header">
          <span class="bpm-header-left">
            <Folder size={14} class="bpm-hdr-ico" />
            <span class="bpm-hdr-name">{activeProject.name}</span>
          </span>
          {#if activeChat?.worktree_path}
            <span class="bpm-mode-pill">Worktree</span>
          {/if}
        </div>

        {#if activeChat?.worktree_path}
          <div class="bpm-path-row">
            <code class="bpm-path" title={activeChat.worktree_path}>
              {activeChat.worktree_path}
            </code>
            <button
              type="button"
              class="bpm-copy-btn"
              onclick={() => void copyWorktreePath()}
              aria-label="Copy worktree path"
              title="Copy worktree path"
            >
              <Copy size={12} />
            </button>
          </div>
        {/if}

        {#if showSearch}
          <div class="bpm-search-wrap">
            <input
              bind:this={searchInputEl}
              type="text"
              class="bpm-search"
              bind:value={search}
              placeholder="Filter branches..."
              aria-label="Filter branches"
              role="combobox"
              aria-expanded={filteredBranches.length > 0}
              aria-controls={filteredBranches.length > 0 ? listboxId : undefined}
              aria-autocomplete="list"
              aria-activedescendant={activeDescendantId}
              oninput={() => (highlightedIndex = 0)}
              onkeydown={handleListKeydown}
              autocomplete="off"
              spellcheck="false"
            />
          </div>
        {/if}

        {#if !isNewChat && streaming}
          <p class="bpm-notice" role="note">{STREAMING_NOTICE}</p>
        {/if}

        {#if loading && allBranches.length === 0}
          <div class="bpm-empty" role="status">Loading branches…</div>
        {:else if branchError && allBranches.length === 0}
          <div class="bpm-error" role="alert">
            <span class="bpm-error-text">
              <TriangleAlert size={13} aria-hidden="true" />
              <span>Couldn't load branches</span>
            </span>
            <button type="button" class="bpm-retry-btn" title={branchError} onclick={retryBranches}>
              Retry
            </button>
          </div>
        {:else if filteredBranches.length === 0}
          <div class="bpm-empty" role="status">No matching branches</div>
        {:else}
          <!-- With a filter input the input owns focus (combobox); otherwise the listbox itself
               takes focus and points at the highlighted option. -->
          <div
            bind:this={listboxEl}
            id={listboxId}
            class="bpm-list"
            role="listbox"
            aria-label="Branches"
            aria-busy={switching}
            tabindex={showSearch ? -1 : 0}
            aria-activedescendant={showSearch ? undefined : activeDescendantId}
            onkeydown={showSearch ? undefined : handleListKeydown}
          >
            {#each filteredBranches as branch, idx (branch.name)}
              {@const checked = selectedBranch === branch.name}
              {@const blocked = !isNewChat && streaming && !checked}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                id={optionId(idx)}
                class="bpm-item"
                class:selected={checked}
                class:highlighted={idx === highlightedIndex}
                class:busy={switching}
                class:blocked
                role="option"
                aria-selected={checked}
                aria-disabled={switching || blocked}
                tabindex="-1"
                title={blocked ? STREAMING_NOTICE : branch.name}
                onmouseenter={() => (highlightedIndex = idx)}
                onmousedown={(e) => e.preventDefault()}
                onclick={() => void selectBranch(branch.name)}
              >
                <span class="bpm-item-left">
                  <GitBranch size={14} class="bpm-item-ico" />
                  <span class="bpm-item-name">{branch.name}</span>
                </span>
                {#if switchingTo === branch.name}
                  <LoaderCircle size={14} class="bpm-spinner" aria-label="Switching branch" />
                {:else if checked}
                  <Check size={15} class="bpm-check" aria-hidden="true" />
                {/if}
              </div>
            {/each}
          </div>
        {/if}

        {#if confirmBranch}
          <div class="bpm-confirm" role="group" aria-labelledby={`bpm-confirm-${instanceUid}`}>
            <p id={`bpm-confirm-${instanceUid}`} class="bpm-confirm-text" role="alert">
              {uncommittedCount} uncommitted {uncommittedCount === 1 ? 'file' : 'files'} — switch to
              <strong>{confirmBranch}</strong>?
            </p>
            <div class="bpm-confirm-actions">
              <button
                type="button"
                class="btn btn-secondary bpm-confirm-btn"
                bind:this={confirmCancelEl}
                onclick={cancelConfirm}
              >
                Cancel
              </button>
              <button
                type="button"
                class="btn btn-primary bpm-confirm-btn"
                disabled={switching || streaming}
                onclick={() => confirmBranch && void selectBranch(confirmBranch)}
              >
                Switch anyway
              </button>
            </div>
          </div>
        {/if}

        <div class="bpm-divider" role="separator"></div>

        {#if isNewChat}
          <button
            type="button"
            class="bpm-worktree-item"
            class:selected={store.pendingUseWorktree}
            aria-pressed={store.pendingUseWorktree}
            onclick={() => void handleWorktreeAction()}
          >
            <GitFork size={15} class="bpm-wt-ico" />
            <span class="bpm-wt-copy">
              <span class="bpm-wt-title">Work in a New Worktree</span>
              <span class="bpm-wt-sub">Keeps your checkout untouched</span>
            </span>
            {#if store.pendingUseWorktree}
              <Check size={15} class="bpm-check" />
            {/if}
          </button>
        {:else}
          <button
            type="button"
            class="bpm-worktree-item"
            disabled={switching}
            onclick={() => void handleWorktreeAction()}
          >
            <GitFork size={15} class="bpm-wt-ico" />
            <span class="bpm-wt-copy">
              <span class="bpm-wt-title">Work in a New Worktree</span>
              <span class="bpm-wt-sub">
                {#if switching}
                  Updating workspace…
                {:else if activeChat?.worktree_path}
                  Create a fresh isolated worktree
                {:else}
                  Keeps your checkout untouched
                {/if}
              </span>
            </span>
          </button>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .bpm-anchor {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }

  .bpm-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 8px;
    border-radius: 9px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 450;
    cursor: pointer;
    max-width: 260px;
    min-width: 0;
    overflow: hidden;
    transition: background 0.12s ease;
  }

  @container composer (max-width: 520px) {
    .bpm-trigger {
      max-width: 140px;
    }

    .bpm-wt-tag {
      display: none;
    }
  }

  .bpm-trigger:hover,
  .bpm-trigger.open {
    background: var(--bg-surface-hover);
  }

  .bpm-trigger :global(.bpm-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .bpm-trigger :global(.bpm-ico.wt) {
    color: var(--accent-text);
  }

  .bpm-branch {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-strong);
  }

  .bpm-wt-tag {
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 400;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .bpm-trigger :global(.bpm-caret) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .bpm-popover {
    position: fixed;
    min-width: 220px;
    max-width: 380px;
    padding: 6px;
    border-radius: 14px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: var(--shadow-pop);
    z-index: var(--z-popover);
    outline: none;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .bpm-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 9px 4px;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .bpm-header-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .bpm-header :global(.bpm-hdr-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .bpm-hdr-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bpm-search-wrap {
    padding: 2px 4px 4px;
  }

  .bpm-search {
    width: 100%;
    padding: 6px 8px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    outline: none;
    background: var(--bg-surface);
    color: var(--text-strong);
    font-size: 13px;
    font-family: inherit;
  }

  .bpm-search:focus {
    border-color: var(--accent-border);
  }

  .bpm-search:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .bpm-search::placeholder {
    color: var(--text-muted);
  }

  .bpm-list {
    display: flex;
    flex-direction: column;
    gap: 1px;
    max-height: 220px;
    overflow-y: auto;
  }

  .bpm-empty {
    padding: 10px 9px;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .bpm-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 9px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 450;
    cursor: pointer;
    text-align: left;
    transition: background 0.1s ease, box-shadow 0.1s ease;
    user-select: none;
  }

  .bpm-item:hover {
    background: var(--bg-surface-hover);
  }

  .bpm-list:focus-visible {
    outline: none;
  }

  /* Keyboard highlight is a ring, separate from the ✓ selection, so it shows on the selected row. */
  .bpm-list:focus-visible .bpm-item.highlighted,
  .bpm-search-wrap:focus-within ~ .bpm-list .bpm-item.highlighted {
    box-shadow: inset 0 0 0 1.5px var(--focus-ring);
  }

  .bpm-item.highlighted {
    background: var(--bg-surface-hover);
  }

  .bpm-item.selected {
    color: var(--text-strong);
    font-weight: 550;
  }

  .bpm-item-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .bpm-item-left :global(.bpm-item-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .bpm-item-left :global(.bpm-item-ico.wt) {
    color: var(--accent-text);
  }

  .bpm-item-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bpm-popover :global(.bpm-check) {
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .bpm-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 5px 4px;
  }

  .bpm-worktree-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 9px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    transition: background 0.1s ease;
  }

  .bpm-worktree-item:hover,
  .bpm-worktree-item:focus-visible {
    background: var(--bg-surface-hover);
  }

  .bpm-worktree-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .bpm-worktree-item :global(.bpm-wt-ico) {
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .bpm-wt-copy {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .bpm-wt-title {
    font-size: 13.5px;
    font-weight: 550;
    color: var(--text-strong);
    line-height: 1.25;
  }

  .bpm-wt-sub {
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.25;
  }

  .bpm-item.busy,
  .bpm-worktree-item:disabled {
    opacity: 0.6;
    cursor: wait;
  }

  .bpm-item.blocked {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .bpm-popover :global(.bpm-spinner) {
    color: var(--text-secondary);
    flex-shrink: 0;
    animation: bpm-spin 0.9s linear infinite;
  }

  @keyframes bpm-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .bpm-notice {
    margin: 2px 4px 4px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    color: var(--text-primary);
    font-size: 12px;
    line-height: 1.35;
  }

  .bpm-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 9px;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .bpm-error-text {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .bpm-error-text :global(svg) {
    color: var(--danger);
    flex-shrink: 0;
  }

  .bpm-retry-btn {
    flex-shrink: 0;
    height: 24px;
    padding: 0 9px;
    border-radius: 6px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--accent-text);
    font-size: 12px;
    font-weight: 600;
  }

  .bpm-retry-btn:hover {
    background: var(--bg-surface-hover);
  }

  .bpm-confirm {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 4px 4px 2px;
    padding: 8px 9px;
    border-radius: 9px;
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
  }

  .bpm-confirm-text {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }

  .bpm-confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .bpm-confirm-btn {
    height: 26px;
    padding: 0 10px;
    font-size: 12px;
  }

  .bpm-mode-pill {
    font-size: 11px;
    font-weight: 500;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .bpm-path-row {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 2px 4px 4px;
    padding: 5px 8px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .bpm-path {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bpm-copy-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .bpm-copy-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }
</style>
