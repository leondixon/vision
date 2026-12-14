<script lang="ts">
  import { Folder, GitBranch, GitFork, Check, ChevronDown, Copy } from 'lucide-svelte';
  import { filterBranches } from '../gitBranches';
  import { listenOutsideClick } from '../outsideClick';
  import { store } from '../stores/app.svelte';

  let open = $state(false);
  let search = $state('');
  let switching = $state(false);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let popoverStyle = $state('');

  const POPOVER_WIDTH = 300;
  const EDGE_PAD = 10;

  function updatePopoverPosition() {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));
    const left = Math.max(EDGE_PAD, Math.min(vw - width - EDGE_PAD, rect.left));
    const bottom = Math.round(vh - rect.top + 8);
    const maxHeight = Math.max(180, Math.floor(rect.top - 8 - EDGE_PAD));
    popoverStyle = `left: ${Math.round(left)}px; width: ${Math.round(width)}px; bottom: ${bottom}px; max-height: ${maxHeight}px`;
  }

  const activeChat = $derived(store.activeChat);
  const activeProject = $derived(store.activeProject);
  const branchInfo = $derived(store.activeProjectBranches);
  const loading = $derived(store.activeProjectBranchesLoading);

  const isNewChat = $derived(!activeChat);
  const allBranches = $derived(branchInfo?.branches ?? []);
  const filteredBranches = $derived(filterBranches(allBranches, search));
  const showSearch = $derived(allBranches.length > 8);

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

  function closeMenu(restoreFocus = false) {
    open = false;
    search = '';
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
      requestAnimationFrame(() => {
        updatePopoverPosition();
        if (showSearch && searchInputEl) {
          searchInputEl.focus();
        } else {
          const firstItem = popoverEl?.querySelector<HTMLButtonElement>(
            'button[role="menuitemradio"][aria-checked="true"], button[role="menuitemradio"], button[role="menuitemcheckbox"], button[role="menuitem"]'
          );
          if (firstItem) firstItem.focus();
          else popoverEl?.focus();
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
    if (switching) return;
    if (!activeChat?.worktree_path && selectedBranch === name) {
      closeMenu(true);
      return;
    }
    switching = true;
    try {
      const ok = await store.switchActiveChatBranch(name);
      if (ok) closeMenu(true);
    } finally {
      switching = false;
    }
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

  function handlePopoverKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closeMenu(true);
      return;
    }

    const items = Array.from(
      popoverEl?.querySelectorAll<HTMLButtonElement>(
        'button[role="menuitemradio"], button[role="menuitemcheckbox"], button[role="menuitem"]'
      ) ?? []
    );
    if (items.length === 0) return;

    const active = document.activeElement as HTMLElement | null;
    const idx = active ? items.indexOf(active as HTMLButtonElement) : -1;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      const next = idx < 0 ? 0 : (idx + 1) % items.length;
      items[next]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      const prev = idx <= 0 ? items.length - 1 : idx - 1;
      items[prev]?.focus();
    } else if (e.key === 'Home' && active !== searchInputEl) {
      e.preventDefault();
      items[0]?.focus();
    } else if (e.key === 'End' && active !== searchInputEl) {
      e.preventDefault();
      items[items.length - 1]?.focus();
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
      aria-haspopup="menu"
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
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <div
        bind:this={popoverEl}
        class="bpm-popover"
        style={popoverStyle}
        role="menu"
        aria-label={`Branches for ${activeProject.name}`}
        tabindex="-1"
        onclick={(e) => e.stopPropagation()}
        onkeydown={handlePopoverKeydown}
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
              autocomplete="off"
              spellcheck="false"
            />
          </div>
        {/if}

        <div class="bpm-list">
          {#if loading && allBranches.length === 0}
            <div class="bpm-empty">Loading branches…</div>
          {:else if filteredBranches.length === 0}
            <div class="bpm-empty">No matching branches</div>
          {:else}
            {#each filteredBranches as branch (branch.name)}
              {@const checked = selectedBranch === branch.name}
              <button
                type="button"
                class="bpm-item"
                class:selected={checked}
                role="menuitemradio"
                aria-checked={checked}
                disabled={switching}
                title={branch.name}
                onclick={() => void selectBranch(branch.name)}
              >
                <span class="bpm-item-left">
                  <GitBranch size={14} class="bpm-item-ico" />
                  <span class="bpm-item-name">{branch.name}</span>
                </span>
                {#if checked}
                  <Check size={15} class="bpm-check" />
                {/if}
              </button>
            {/each}
          {/if}
        </div>

        <div class="bpm-divider" role="separator"></div>

        {#if isNewChat}
          <button
            type="button"
            class="bpm-worktree-item"
            class:selected={store.pendingUseWorktree}
            role="menuitemcheckbox"
            aria-checked={store.pendingUseWorktree}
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
            role="menuitem"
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
    transition: background 0.12s ease;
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
    color: var(--accent-color);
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
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.5);
    z-index: 250;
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
    transition: background 0.1s ease;
  }

  .bpm-item:hover,
  .bpm-item:focus-visible {
    background: var(--bg-surface-hover);
    outline: none;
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
    color: var(--accent-color);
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
    outline: none;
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

  .bpm-item:disabled,
  .bpm-worktree-item:disabled {
    opacity: 0.6;
    cursor: wait;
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
