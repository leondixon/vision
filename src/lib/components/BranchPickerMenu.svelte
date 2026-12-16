<script lang="ts">
  import { Folder, GitBranch, GitFork, Check, ChevronDown, Copy, TriangleAlert } from 'lucide-svelte';
  import { filterBranches } from '../gitBranches';
  import { store } from '../stores/app.svelte';
  import Popover from './ui/Popover.svelte';
  import SearchInput from './ui/SearchInput.svelte';
  import Switch from './ui/Switch.svelte';
  import ConfirmBar from './ui/ConfirmBar.svelte';
  import Badge from './ui/Badge.svelte';
  import Button from './ui/Button.svelte';
  import IconButton from './ui/IconButton.svelte';
  import Spinner from './ui/Spinner.svelte';

  let open = $state(false);
  let search = $state('');
  let switching = $state(false);
  /** Branch the user clicked; drives the row spinner while checkout runs. */
  let switchingTo = $state<string | null>(null);
  /** Branch awaiting "Switch anyway" because the working tree has uncommitted files. */
  let confirmBranch = $state<string | null>(null);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let popoverEl = $state<HTMLDivElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let listboxEl = $state<HTMLDivElement | null>(null);
  let highlightedIndex = $state(0);

  const instanceUid = Math.random().toString(36).slice(2, 8);
  const listboxId = `bpm-listbox-${instanceUid}`;
  const optionId = (idx: number) => `bpm-opt-${instanceUid}-${idx}`;
  const wtSwitchId = `bpm-wt-switch-${instanceUid}`;
  const wtTitleId = `bpm-wt-title-${instanceUid}`;
  const wtSubId = `bpm-wt-sub-${instanceUid}`;
  const POPOVER_WIDTH = 'min(300px, calc(100vw - 20px))';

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

  function closeMenu(restoreFocus = false) {
    open = false;
    search = '';
    confirmBranch = null;
    if (restoreFocus) {
      requestAnimationFrame(() => triggerEl?.focus());
    }
  }

  function toggleMenu() {
    open = !open;
    if (open) {
      search = '';
      if (activeProject) {
        void store.refreshProjectBranches(activeProject.id);
      }
      const selectedIdx = filteredBranches.findIndex((b) => b.name === selectedBranch);
      highlightedIndex = selectedIdx >= 0 ? selectedIdx : 0;
      requestAnimationFrame(() => {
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
      {#if isWorktreeMode}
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

    <Popover
      {open}
      anchorEl={triggerEl}
      onClose={closeMenu}
      popoverKey="branch-picker"
      placement="top"
      offset={8}
      ariaLabel={`Branches for ${activeProject.name}`}
      minWidth={POPOVER_WIDTH}
      maxWidth={POPOVER_WIDTH}
      bind:panelEl={popoverEl}
    >
      <div class="bpm-body">
        <div class="bpm-header">
          <span class="bpm-header-left">
            <Folder size={14} class="bpm-hdr-ico" />
            <span class="bpm-hdr-name">{activeProject.name}</span>
          </span>
          {#if activeChat?.worktree_path}
            <Badge size="xs" variant="outline" pill>Worktree</Badge>
          {/if}
        </div>

        {#if activeChat?.worktree_path}
          <div class="bpm-path-row">
            <code class="bpm-path" title={activeChat.worktree_path}>
              {activeChat.worktree_path}
            </code>
            <IconButton size="xs" ariaLabel="Copy worktree path" onclick={() => void copyWorktreePath()}>
              <Copy size={12} />
            </IconButton>
          </div>
        {/if}

        {#if showSearch}
          <div class="bpm-search-wrap">
            <SearchInput
              bind:value={search}
              bind:inputEl={searchInputEl}
              size="sm"
              placeholder="Filter branches..."
              ariaLabel="Filter branches"
              role="combobox"
              aria-expanded={filteredBranches.length > 0}
              aria-controls={filteredBranches.length > 0 ? listboxId : undefined}
              aria-autocomplete="list"
              aria-activedescendant={activeDescendantId}
              oninput={() => (highlightedIndex = 0)}
              onClear={() => (highlightedIndex = 0)}
              onkeydown={handleListKeydown}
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
            <Button size="xs" title={branchError} onclick={retryBranches}>Retry</Button>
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
                  <Spinner size={14} label="Switching branch" />
                {:else if checked}
                  <Check size={15} class="bpm-check" aria-hidden="true" />
                {/if}
              </div>
            {/each}
          </div>
        {/if}

        {#if confirmBranch}
          <div class="bpm-confirm">
            <ConfirmBar
              compact
              tone="accent"
              message={`${uncommittedCount} uncommitted ${uncommittedCount === 1 ? 'file' : 'files'} — switch to ${confirmBranch}?`}
              confirmLabel="Switch anyway"
              busy={switching}
              onConfirm={() => confirmBranch && void selectBranch(confirmBranch)}
              onCancel={cancelConfirm}
            />
          </div>
        {/if}

        <div class="bpm-divider" role="separator"></div>

        {#if isNewChat}
          <label class="bpm-worktree-item" for={wtSwitchId}>
            <GitFork size={15} class="bpm-wt-ico" />
            <span class="bpm-wt-copy">
              <span id={wtTitleId} class="bpm-wt-title">Work in a New Worktree</span>
              <span id={wtSubId} class="bpm-wt-sub">Keeps your checkout untouched</span>
            </span>
            <Switch
              id={wtSwitchId}
              size="sm"
              checked={store.pendingUseWorktree}
              labelledBy={wtTitleId}
              describedBy={wtSubId}
              onChange={(checked) => void store.setPendingUseWorktree(checked)}
            />
          </label>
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
    </Popover>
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
    gap: 4px;
    height: 28px;
    padding: 0 6px;
    border-radius: 8px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 450;
    cursor: pointer;
    max-width: 210px;
    min-width: 0;
    overflow: hidden;
    transition: background 0.12s ease;
  }

  @container composer (max-width: 620px) {
    .bpm-trigger {
      max-width: 150px;
      padding: 0 5px;
      font-size: 12px;
    }

    .bpm-wt-tag {
      display: none;
    }
  }

  @container composer (max-width: 510px) {
    .bpm-trigger {
      max-width: 125px;
    }
  }

  @container composer (max-width: 460px) {
    .bpm-trigger :global(.bpm-caret) {
      display: none;
    }
  }

  @container composer (max-width: 380px) {
    .bpm-trigger {
      max-width: 110px;
      padding: 0 4px;
      gap: 3px;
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
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-strong);
  }

  .bpm-wt-tag {
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 400;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .bpm-trigger :global(.bpm-caret) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .bpm-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 2px;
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

  .bpm-item-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bpm-item :global(.bpm-check) {
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .bpm-item :global(.ui-spinner) {
    color: var(--text-secondary);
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

  .bpm-confirm {
    margin: 4px 4px 2px;
    overflow-wrap: anywhere;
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
</style>
