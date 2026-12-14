<script lang="ts">
  import {
    RefreshCw,
    Square,
    X,
    AlertTriangle,
    AlertCircle,
    LayoutDashboard,
    MessagesSquare,
    Users,
    Network,
    Sparkles,
    Terminal
  } from 'lucide-svelte';
  import { onMount, tick } from 'svelte';
  import { swarmStore, SWARM_STATE_GLYPH, type SwarmAlert } from '../../stores/swarm.svelte';
  import type { SwarmSubTab } from '../../swarmTypes';
  import SwarmOverviewTab from './SwarmOverviewTab.svelte';
  import SwarmBoardTab from './SwarmBoardTab.svelte';
  import SwarmMembersTab from './SwarmMembersTab.svelte';
  import SwarmGraphTab from './SwarmGraphTab.svelte';

  const SUB_TABS: { id: SwarmSubTab; label: string }[] = [
    { id: 'overview', label: 'Overview' },
    { id: 'board', label: 'Board' },
    { id: 'members', label: 'Members' },
    { id: 'graph', label: 'Graph' }
  ];

  let tablistEl = $state<HTMLDivElement | null>(null);
  let highlightedMember = $state<string | null>(null);
  let confirmingStop = $state(false);
  let stopping = $state(false);
  let refreshing = $state(false);
  let stopCancelBtn = $state<HTMLButtonElement | null>(null);
  let stopBtn = $state<HTMLButtonElement | null>(null);
  let statusBadgeEl = $state<HTMLSpanElement | null>(null);
  // Non-reactive: newest alert already announced, so each stall/quota alert is read once.
  let lastAnnouncedAlertAt = Date.now();

  onMount(() => swarmStore.useClock());
  // Non-reactive: last swarm id seen, to reset per-swarm UI state on any selection change.
  let lastSwarmId: string | null = null;

  // Move focus onto the safe Cancel button when the inline confirmation opens.
  $effect(() => {
    if (confirmingStop && stopCancelBtn) stopCancelBtn.focus();
  });

  const meta = $derived(swarmStore.activeSwarmMeta);
  const snapshot = $derived(swarmStore.snapshot);
  const overview = $derived(snapshot?.overview ?? null);
  const status = $derived(String(overview?.status ?? meta?.status ?? ''));
  const isLive = $derived(status === 'live');
  const activeCount = $derived(overview?.active_member_count ?? meta?.active_members ?? 0);
  const counts = $derived(swarmStore.memberCounts);
  const healthTotal = $derived(counts.working + counts.waiting + counts.attention + counts.stopped);
  const healthSegments = $derived(
    (['attention', 'working', 'waiting', 'stopped'] as const)
      .map((k) => ({ k, n: counts[k] }))
      .filter((s) => s.n > 0)
  );
  const healthSummary = $derived(
    `${counts.working} working, ${counts.waiting} waiting, ${counts.attention} need attention${
      counts.stopped ? `, ${counts.stopped} stopped` : ''
    }`
  );
  const boardCount = $derived(overview?.board_count ?? snapshot?.board.length ?? 0);
  const tasksDone = $derived(overview?.tasks_done ?? 0);
  const tasksTotal = $derived(overview?.tasks_total ?? 0);
  const recentAlerts = $derived(swarmStore.chatAlerts.slice(-3).reverse());
  const activeTab = $derived(swarmStore.activeSubTab);

  // Reset per-swarm UI state whenever the selected swarm changes (from any source: switcher,
  // syncForChat, titlebar pill) and disarm Stop once the swarm is no longer live.
  $effect(() => {
    const id = swarmStore.selectedSwarmId;
    if (id !== lastSwarmId) {
      lastSwarmId = id;
      confirmingStop = false;
      highlightedMember = null;
    }
    if (!isLive) confirmingStop = false;
  });

  // Alerts render without a live region (SWARM-06); announce each new one once instead.
  $effect(() => {
    const newest = swarmStore.chatAlerts.at(-1);
    if (!newest || newest.at <= lastAnnouncedAlertAt) return;
    lastAnnouncedAlertAt = newest.at;
    swarmStore.announce(alertText(newest));
  });

  function statusLabel(s: string): string {
    if (s === 'live') return 'Live';
    if (s === 'done') return 'Done';
    if (s === 'stopped') return 'Stopped';
    return s ? s.charAt(0).toUpperCase() + s.slice(1) : 'Unknown';
  }

  function statusGlyph(s: string): string {
    if (s === 'live') return '●';
    if (s === 'done') return '✓';
    if (s === 'stopped') return '■';
    return '○';
  }

  function swarmTitle(id: string): string {
    return swarmStore.chatSwarms.find((s) => s.id === id)?.title || id;
  }

  function alertText(a: SwarmAlert): string {
    if (a.kind === 'stall') return `@${a.target} looks stalled${a.reason ? ` — ${a.reason}` : ''}`;
    return `Quota warning for @${a.member} (${a.pool})${a.detail ? ` — ${a.detail}` : ''}`;
  }

  async function refreshAll() {
    refreshing = true;
    try {
      await swarmStore.refreshSwarms();
      if (swarmStore.selectedSwarmId) await swarmStore.refreshSnapshot(swarmStore.selectedSwarmId);
    } finally {
      refreshing = false;
    }
  }

  async function confirmStop() {
    stopping = true;
    let ok = false;
    try {
      ok = await swarmStore.stopActiveSwarm();
    } finally {
      stopping = false;
      confirmingStop = false;
    }
    // The confirm group unmounts; land focus somewhere stable instead of <body>.
    await tick();
    if (ok) {
      statusBadgeEl?.focus();
      swarmStore.announce('Clank stopped');
    } else {
      (stopBtn ?? statusBadgeEl)?.focus();
    }
  }

  async function cancelStop() {
    confirmingStop = false;
    await tick();
    stopBtn?.focus();
  }

  function handleStopKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      // Mid-request the confirm group must stay put so focus lands correctly when it resolves.
      if (stopping) return;
      void cancelStop();
    }
  }

  function selectSubTab(tab: SwarmSubTab) {
    swarmStore.setActiveSubTab(tab);
  }

  function handleTabKeydown(e: KeyboardEvent, idx: number) {
    let next = idx;
    if (e.key === 'ArrowRight') next = (idx + 1) % SUB_TABS.length;
    else if (e.key === 'ArrowLeft') next = (idx - 1 + SUB_TABS.length) % SUB_TABS.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = SUB_TABS.length - 1;
    else return;
    e.preventDefault();
    selectSubTab(SUB_TABS[next].id);
    tablistEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus();
  }

  function goToMember(name: string) {
    highlightedMember = name;
    swarmStore.openMembers('all');
  }

  /** `seq` jumps to a post; a member name filters the Board to that author. */
  function goToBoard(target?: number | string) {
    if (typeof target === 'number') swarmStore.focusBoard({ seq: target });
    else if (typeof target === 'string' && target) swarmStore.focusBoard({ author: target });
    else selectSubTab('board');
  }

  function showAttention() {
    highlightedMember = null;
    swarmStore.openMembers('attention');
  }

  function showAllMembers() {
    highlightedMember = null;
    swarmStore.openMembers('all');
  }
</script>

<div class="swarm-panel">
  <div class="sr-only" role="status" aria-live="polite">{swarmStore.announcement}</div>
  {#if swarmStore.chatSwarms.length === 0}
    <div class="swarm-scroll">
      {#if swarmStore.listError}
        <section class="swarm-card error" role="alert">
          <div class="card-head danger">
            <AlertCircle size={15} />
            <h3>Couldn't load clanks</h3>
          </div>
          <p class="muted selectable">{swarmStore.listError}</p>
          <div>
            <button type="button" class="btn primary" onclick={() => void refreshAll()} disabled={refreshing}>
              Retry
            </button>
          </div>
        </section>
      {:else if swarmStore.loadingList}
        <p class="panel-empty" role="status">Loading clanks…</p>
      {:else}
        <section class="empty-state" aria-labelledby="swarm-empty-title">
          <span class="empty-icon" aria-hidden="true"><Sparkles size={20} /></span>
          <h3 id="swarm-empty-title">No clanks yet</h3>
          <p>
            A clank is a team of agents — Claude, Gemini and more — that split a task into parallel
            lanes, coordinate on a shared board, review each other across model families, and
            report back here in real time.
          </p>
          <div class="empty-cmd">
            <Terminal size={13} aria-hidden="true" />
            <span>Type <code>/clank</code> followed by your goal in any chat to launch one.</span>
          </div>
          <ul class="empty-points">
            <li><LayoutDashboard size={12} aria-hidden="true" /> Overview of goal, threads &amp; team</li>
            <li><MessagesSquare size={12} aria-hidden="true" /> Live board of agent posts</li>
            <li><Network size={12} aria-hidden="true" /> Spawn &amp; mention graph</li>
          </ul>
          <button type="button" class="btn secondary" onclick={() => void refreshAll()} disabled={refreshing}>
            <RefreshCw size={12} class={refreshing ? 'swarm-spin' : ''} />
            <span>{refreshing ? 'Refreshing…' : 'Refresh'}</span>
          </button>
        </section>
      {/if}
    </div>
  {:else}
    <div class="swarm-top">
      <div class="top-row">
        <label for="swarm-switcher" class="sr-only">Select clank</label>
        <select
          id="swarm-switcher"
          class="swarm-select"
          aria-label="Select clank"
          value={swarmStore.selectedSwarmId ?? ''}
          onchange={(e) => {
            const id = (e.currentTarget as HTMLSelectElement).value;
            confirmingStop = false;
            highlightedMember = null;
            void swarmStore.selectSwarm(id || null);
          }}
        >
          {#if !swarmStore.selectedSwarmId}
            <option value="" disabled>Select a clank…</option>
          {/if}
          {#each swarmStore.chatSwarms as s (s.id)}
            <option value={s.id}>
              {statusGlyph(String(s.status))} {s.title || s.id} · #{s.head_seq}
            </option>
          {/each}
        </select>

        <button
          type="button"
          class="icon-btn"
          onclick={() => void refreshAll()}
          disabled={refreshing}
          aria-label="Refresh clank"
          title="Refresh"
        >
          <RefreshCw size={13} class={refreshing ? 'swarm-spin' : ''} />
        </button>

        {#if isLive && !confirmingStop}
          <button
            bind:this={stopBtn}
            type="button"
            class="btn stop"
            onclick={() => (confirmingStop = true)}
            aria-label="Stop clank"
            title="Stop all agents in this clank"
          >
            <Square size={10} fill="currentColor" />
            <span>Stop</span>
          </button>
        {/if}
      </div>

      {#if confirmingStop}
        <div class="stop-confirm" role="group" aria-label="Confirm stop clank">
          <span id="swarm-stop-q">Stop every agent in this clank?</span>
          <div class="stop-actions">
            <button
              type="button"
              class="btn danger"
              aria-describedby="swarm-stop-q"
              onclick={() => void confirmStop()}
              onkeydown={handleStopKeydown}
              disabled={stopping}
            >
              {stopping ? 'Stopping…' : 'Stop clank'}
            </button>
            <button
              bind:this={stopCancelBtn}
              type="button"
              class="btn secondary"
              onclick={() => void cancelStop()}
              onkeydown={handleStopKeydown}
              disabled={stopping}
            >
              Cancel
            </button>
          </div>
        </div>
      {/if}

      {#if meta}
        <div class="status-row">
          <span
            bind:this={statusBadgeEl}
            class="status-badge st-{status || 'unknown'}"
            tabindex="-1"
            aria-label={`Clank status: ${statusLabel(status)}`}
          >
            {#if isLive}<span class="live-dot" aria-hidden="true"></span>{/if}
            {statusLabel(status)}
          </span>
          {#if tasksTotal > 0}
            <span class="progress-pill" title="Tasks done">
              <span class="mini-bar" aria-hidden="true">
                <span class="mini-fill" style:width={`${Math.round((tasksDone / tasksTotal) * 100)}%`}></span>
              </span>
              {tasksDone}/{tasksTotal} tasks
            </span>
          {/if}
          <span class="seq-pill" title="Board head sequence">#{meta.head_seq}</span>
        </div>

        {#if snapshot && healthTotal > 0}
          <div class="health" role="group" aria-label="Team health">
            <div class="health-bar" role="img" aria-label={healthSummary}>
              {#each healthSegments as seg (seg.k)}
                <span class="health-seg st-{seg.k}" style:flex-grow={seg.n}></span>
              {/each}
            </div>
            <div class="health-chips">
              <button
                type="button"
                class="health-chip st-working"
                onclick={showAllMembers}
                aria-label={`${counts.working} working. Show members`}
              >
                <span class="st-glyph st-working" aria-hidden="true">{SWARM_STATE_GLYPH.working}</span>
                {counts.working} working
              </button>
              <span class="sep" aria-hidden="true">·</span>
              <button
                type="button"
                class="health-chip st-waiting"
                onclick={showAllMembers}
                aria-label={`${counts.waiting} waiting. Show members`}
              >
                <span class="st-glyph st-waiting" aria-hidden="true">{SWARM_STATE_GLYPH.waiting}</span>
                {counts.waiting} waiting
              </button>
              <span class="sep" aria-hidden="true">·</span>
              <button
                type="button"
                class="health-chip st-attention"
                class:hot={counts.attention > 0}
                onclick={showAttention}
                aria-label={`${counts.attention} need attention. Show them in Members`}
              >
                <span class="st-glyph st-attention" aria-hidden="true">{SWARM_STATE_GLYPH.attention}</span>
                {counts.attention} attention
                <span aria-hidden="true">›</span>
              </button>
            </div>
          </div>
        {/if}
      {/if}
    </div>

    {#if recentAlerts.length > 0 || swarmStore.actionError || swarmStore.snapshotError}
      <div class="alerts" role="region" aria-label="Clank alerts">
        {#if swarmStore.snapshotError}
          <div class="alert danger" role="alert">
            <AlertCircle size={13} />
            <span class="alert-text selectable">{swarmStore.snapshotError}</span>
            <button type="button" class="alert-action" onclick={() => void swarmStore.refreshSnapshot()}>Retry</button>
          </div>
        {/if}
        {#if swarmStore.actionError}
          <div class="alert danger" role="alert">
            <AlertCircle size={13} />
            <span class="alert-text selectable">{swarmStore.actionError}</span>
            <button
              type="button"
              class="alert-x"
              aria-label="Dismiss error"
              onclick={() => (swarmStore.actionError = null)}
            >
              <X size={12} />
            </button>
          </div>
        {/if}
        {#each recentAlerts as a (a.at)}
          <div class="alert warn">
            <AlertTriangle size={13} />
            <span class="alert-text">
              {#if a.swarm_id !== swarmStore.selectedSwarmId}
                <strong>{swarmTitle(a.swarm_id)}:</strong>
              {/if}
              {alertText(a)}
            </span>
            {#if a.kind === 'stall' && a.swarm_id === swarmStore.selectedSwarmId}
              <button type="button" class="alert-action" onclick={() => goToMember(a.target)}>View</button>
            {/if}
            <button
              type="button"
              class="alert-x"
              aria-label="Dismiss alert"
              onclick={() => swarmStore.dismissAlert(a.at)}
            >
              <X size={12} />
            </button>
          </div>
        {/each}
      </div>
    {/if}

    <div bind:this={tablistEl} class="sub-tabs" role="tablist" aria-label="Clank views">
      {#each SUB_TABS as tab, idx (tab.id)}
        {@const selected = activeTab === tab.id}
        <button
          type="button"
          role="tab"
          id={`swarm-tab-${tab.id}`}
          aria-selected={selected}
          aria-controls={selected ? `swarm-panel-${tab.id}` : undefined}
          tabindex={selected ? 0 : -1}
          class="sub-tab"
          class:active={selected}
          onclick={() => selectSubTab(tab.id)}
          onkeydown={(e) => handleTabKeydown(e, idx)}
        >
          {#if tab.id === 'overview'}
            <LayoutDashboard size={12} />
          {:else if tab.id === 'board'}
            <MessagesSquare size={12} />
          {:else if tab.id === 'members'}
            <Users size={12} />
          {:else}
            <Network size={12} />
          {/if}
          <span>{tab.label}</span>
          {#if tab.id === 'board' && boardCount > 0}
            <span class="count" aria-label={`${boardCount} posts`}>{boardCount}</span>
          {:else if tab.id === 'members' && activeCount > 0}
            <span class="count" aria-label={`${activeCount} active`}>{activeCount}</span>
          {/if}
        </button>
      {/each}
    </div>

    <div
      id={`swarm-panel-${activeTab}`}
      role="tabpanel"
      aria-labelledby={`swarm-tab-${activeTab}`}
      class="swarm-scroll"
      class:flush={activeTab === 'board' || activeTab === 'members'}
    >
      {#if !snapshot}
        {#if swarmStore.loadingSnapshot}
          <p class="panel-empty" role="status">Loading clank…</p>
        {:else if !swarmStore.selectedSwarmId}
          <p class="panel-empty">Select a clank above to inspect it.</p>
        {:else if !swarmStore.snapshotError}
          <p class="panel-empty">No data for this clank yet.</p>
        {/if}
      {:else if activeTab === 'overview'}
        <SwarmOverviewTab
          onSelectMember={goToMember}
          onSelectBoardSeq={goToBoard}
          onShowAttention={showAttention}
        />
      {:else if activeTab === 'board'}
        <SwarmBoardTab onSelectMember={goToMember} />
      {:else if activeTab === 'members'}
        <SwarmMembersTab {highlightedMember} onJumpToBoard={goToBoard} />
      {:else}
        <SwarmGraphTab onSelectMember={goToMember} onOpenBoardSeq={goToBoard} />
      {/if}
    </div>
  {/if}
</div>

<style>
  .swarm-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .swarm-top {
    padding: 10px 12px 8px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex-shrink: 0;
  }

  .top-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .swarm-select {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 8px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    text-overflow: ellipsis;
  }

  .icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .icon-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 28px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
    border: 1px solid transparent;
  }

  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .btn.primary {
    background: var(--accent-color);
    color: #fff;
  }

  .btn.secondary {
    background: var(--bg-surface);
    border-color: var(--border-medium);
    color: var(--text-primary);
  }

  .btn.secondary:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .btn.stop {
    background: transparent;
    border-color: rgba(229, 72, 77, 0.4);
    color: var(--danger);
  }

  .btn.stop:hover {
    background: rgba(229, 72, 77, 0.1);
  }

  .btn.danger {
    background: var(--danger);
    color: #fff;
  }

  .stop-confirm {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid rgba(229, 72, 77, 0.4);
    background: rgba(229, 72, 77, 0.08);
    font-size: 12px;
    color: var(--text-primary);
  }

  .stop-confirm:focus {
    outline: none;
  }

  .stop-actions {
    display: flex;
    gap: 6px;
  }

  .status-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .status-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .status-badge.st-live {
    background: rgba(63, 185, 80, 0.14);
    color: #3fb950;
  }

  .status-badge.st-done {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  :global(:root[data-theme='light']) .status-badge.st-live {
    color: #1a7f37;
  }

  .status-badge:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .status-badge:focus:not(:focus-visible) {
    outline: none;
  }

  .health {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .health-bar {
    display: flex;
    gap: 2px;
    height: 6px;
    border-radius: 999px;
    overflow: hidden;
    background: var(--bg-surface-active);
  }

  .health-seg {
    flex-basis: 0;
    min-width: 6px;
    background: var(--swarm-st-stopped);
    transition: flex-grow 300ms ease;
  }

  .health-seg.st-working {
    background: var(--swarm-st-working);
  }

  .health-seg.st-waiting {
    background: var(--swarm-st-waiting);
  }

  .health-seg.st-attention {
    background: var(--swarm-st-attention);
  }

  .health-chips {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 2px 4px;
    font-size: 11px;
    color: var(--text-secondary);
  }

  .health-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 20px;
    padding: 0 6px;
    border: 1px solid transparent;
    border-radius: 999px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }

  .health-chip:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .health-chip:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .health-chip.st-attention.hot {
    color: var(--swarm-st-attention);
    border-color: var(--danger-border);
    background: var(--danger-soft);
    font-weight: 600;
  }

  .sep {
    color: var(--text-muted);
  }

  .st-glyph {
    display: inline-block;
    width: 1em;
    text-align: center;
    font-size: 10px;
    line-height: 1;
    color: var(--swarm-st-stopped);
  }

  .st-glyph.st-working {
    color: var(--swarm-st-working);
    animation: st-pulse 1.6s ease-in-out infinite;
  }

  .st-glyph.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-glyph.st-attention {
    color: var(--swarm-st-attention);
  }

  @keyframes st-pulse {
    50% {
      opacity: 0.4;
    }
  }

  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
    animation: pulse-dot 1.6s ease-in-out infinite;
  }

  .progress-pill,
  .seq-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 20px;
    padding: 0 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    font-variant-numeric: tabular-nums;
  }

  .seq-pill {
    font-family: var(--font-mono);
    font-size: 10.5px;
    margin-left: auto;
  }

  .mini-bar {
    width: 36px;
    height: 4px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .mini-fill {
    display: block;
    height: 100%;
    background: var(--accent-color);
    transition: width 300ms ease;
  }

  .alerts {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 0 12px 8px;
    flex-shrink: 0;
  }

  .alert {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding: 6px 8px;
    border-radius: 7px;
    font-size: 11.5px;
    line-height: 1.4;
  }

  .alert :global(svg) {
    flex-shrink: 0;
    margin-top: 1px;
  }

  .alert.warn {
    background: rgba(212, 167, 44, 0.1);
    border: 1px solid rgba(212, 167, 44, 0.35);
    color: var(--text-primary);
  }

  .alert.warn > :global(svg) {
    color: #d4a72c;
  }

  .alert.danger {
    background: rgba(229, 72, 77, 0.08);
    border: 1px solid rgba(229, 72, 77, 0.4);
    color: var(--text-primary);
  }

  .alert.danger > :global(svg) {
    color: var(--danger);
  }

  .alert-text {
    flex: 1;
    min-width: 0;
    word-break: break-word;
  }

  .alert-action {
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    padding: 0 2px;
  }

  .alert-x {
    width: 18px;
    height: 18px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
  }

  .alert-x:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .sub-tabs {
    display: flex;
    align-items: stretch;
    gap: 2px;
    padding: 0 10px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .sub-tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 7px 8px 8px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }

  .sub-tab:hover {
    color: var(--text-primary);
  }

  .sub-tab.active {
    color: var(--text-strong);
  }

  .sub-tab.active::after {
    content: '';
    position: absolute;
    left: 6px;
    right: 6px;
    bottom: -1px;
    height: 2px;
    border-radius: 2px;
    background: var(--accent-color);
  }

  .sub-tab:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
    border-radius: 6px;
  }

  .count {
    font-size: 10px;
    font-weight: 600;
    min-width: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
    text-align: center;
  }

  .sub-tab.active .count {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .swarm-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px;
  }

  .swarm-scroll.flush {
    padding: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .panel-empty {
    margin: 16px 0;
    font-size: 12.5px;
    color: var(--text-muted);
    text-align: center;
  }

  .muted {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .swarm-card {
    padding: 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .swarm-card.error {
    border-color: rgba(229, 72, 77, 0.45);
    background: rgba(229, 72, 77, 0.08);
  }

  .card-head {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .card-head.danger {
    color: var(--danger);
  }

  .card-head h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .empty-state {
    margin: 20px auto 0;
    max-width: 300px;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 10px;
  }

  .empty-icon {
    width: 38px;
    height: 38px;
    border-radius: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .empty-state h3 {
    margin: 2px 0 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .empty-state p {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .empty-cmd {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    width: 100%;
    box-sizing: border-box;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-primary);
    line-height: 1.45;
  }

  .empty-cmd :global(svg) {
    flex-shrink: 0;
    margin-top: 2px;
    color: var(--text-secondary);
  }

  .empty-cmd code {
    font-family: var(--font-mono);
    font-size: 11.5px;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .empty-points {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .empty-points li {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .swarm-panel :global(.swarm-spin) {
    animation: swarm-spin 0.9s linear infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .live-dot,
    .mini-fill,
    .health-seg,
    .st-glyph.st-working,
    .swarm-panel :global(.swarm-spin) {
      animation: none;
      transition: none;
    }
  }

  @keyframes swarm-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
