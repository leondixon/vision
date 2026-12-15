<script lang="ts">
  import {
    RefreshCw,
    Square,
    X,
    AlertTriangle,
    ChevronDown,
    LayoutDashboard,
    Maximize2,
    MessagesSquare,
    Minimize2,
    Users,
    Network,
    Sparkles,
    Terminal
  } from 'lucide-svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { swarmStore, SWARM_STATE_GLYPH, type SwarmAlert } from '../../stores/swarm.svelte';
  import { formatSwarmStatusLabel } from '../../clankCard';
  import type { SwarmMeta, SwarmSubTab } from '../../swarmTypes';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import SwarmOverviewTab from './SwarmOverviewTab.svelte';
  import SwarmBoardTab from './SwarmBoardTab.svelte';
  import SwarmMembersTab from './SwarmMembersTab.svelte';
  import SwarmGraphTab from './SwarmGraphTab.svelte';
  import {
    Badge,
    Banner,
    Button,
    ConfirmBar,
    EmptyState,
    IconButton,
    Spinner,
    Tabs,
    tabId,
    tabPanelId,
    type BadgeTone,
    type TabItem
  } from '../ui';

  type MemberStateFilter = 'all' | 'working' | 'waiting' | 'attention';

  interface Props {
    /** True while the clank is shown at full workspace width instead of in the drawer. */
    expanded?: boolean;
    /** When provided, the header shows an Expand/Collapse toggle. */
    onToggleExpand?: () => void;
  }

  let { expanded = false, onToggleExpand }: Props = $props();

  // The UI user posts to the board as `coordinator` (protocol identity), so @coordinator means "@me".
  const UI_AUTHOR = 'coordinator';
  const STATUS_BADGE_ID = 'swarm-status-badge';

  let highlightedMember = $state<string | null>(null);
  let memberFilterRequest = $state<{ filter: MemberStateFilter; nonce: number } | null>(null);
  let filterNonce = 0;
  let confirmingStop = $state(false);
  let stopping = $state(false);
  let refreshing = $state(false);
  let alertsOpen = $state(false);
  let stopBtn = $state<HTMLButtonElement | null>(null);
  /** Highest board seq the user has seen per swarm (drives the Board tab unread badge). */
  let seenSeqBySwarm = $state<Record<string, number>>({});
  // Non-reactive: newest alert already announced, so each stall/quota alert is read once.
  let lastAnnouncedAlertAt = Date.now();

  onMount(() => swarmStore.useClock());
  // Non-reactive: last swarm id seen, to reset per-swarm UI state on any selection change.
  let lastSwarmId: string | null = null;

  const meta = $derived(swarmStore.activeSwarmMeta);
  const snapshot = $derived(swarmStore.snapshot);
  const overview = $derived(snapshot?.overview ?? null);
  const status = $derived(String(overview?.status ?? meta?.status ?? ''));
  const isLive = $derived(status === 'live');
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
  const tasksDone = $derived(overview?.tasks_done ?? 0);
  const tasksTotal = $derived(overview?.tasks_total ?? 0);
  const activeTab = $derived(swarmStore.activeSubTab);

  const otherSwarms = $derived<SwarmMeta[]>(
    swarmStore.allSwarms.filter((s) => !swarmStore.chatSwarms.some((c) => c.id === s.id))
  );
  const hasAnyClank = $derived(swarmStore.chatSwarms.length > 0 || !!meta);

  /** Alerts for this chat's clanks plus the selected clank (which may be a CLI clank). */
  const panelAlerts = $derived<SwarmAlert[]>(
    swarmStore.alerts.filter(
      (a) =>
        a.swarm_id === swarmStore.selectedSwarmId ||
        swarmStore.chatSwarms.some((s) => s.id === a.swarm_id)
    )
  );
  const recentAlerts = $derived(panelAlerts.slice(-10).reverse());

  const latestSeq = $derived(snapshot?.board.at(-1)?.seq ?? meta?.head_seq ?? 0);
  const unreadPosts = $derived.by(() => {
    const id = swarmStore.selectedSwarmId;
    if (!id || !snapshot || snapshot.meta.id !== id) return [];
    const seen = seenSeqBySwarm[id];
    if (seen === undefined) return [];
    return snapshot.board.filter((m) => m.seq > seen);
  });
  const unreadCount = $derived(unreadPosts.length);
  const mentionCount = $derived(
    unreadPosts.filter((m) => m.author !== UI_AUTHOR && m.mentions.includes(UI_AUTHOR)).length
  );
  const boardBadgeLabel = $derived(
    `${unreadCount} unread ${unreadCount === 1 ? 'post' : 'posts'}${
      mentionCount ? `, ${mentionCount} ${mentionCount === 1 ? 'mentions' : 'mention'} you` : ''
    }`
  );

  const statusTone = $derived<BadgeTone>(isLive ? 'success' : status === 'done' ? 'accent' : 'neutral');

  const subTabs = $derived<TabItem<SwarmSubTab>[]>([
    { id: 'overview', label: 'Overview', icon: overviewIcon },
    {
      id: 'board',
      label: 'Board',
      icon: boardIcon,
      ...(activeTab !== 'board' && unreadCount > 0
        ? {
            badge: mentionCount > 0 ? `@${mentionCount}` : unreadCount,
            badgeTone: mentionCount > 0 ? ('accent' as const) : ('neutral' as const),
            title: boardBadgeLabel
          }
        : {})
    },
    {
      id: 'members',
      label: 'Members',
      icon: membersIcon,
      ...(counts.attention > 0
        ? {
            badge: counts.attention,
            badgeTone: 'danger' as const,
            title: `${counts.attention} need attention`
          }
        : healthTotal > 0
          ? { badge: healthTotal, title: `${healthTotal} ${healthTotal === 1 ? 'agent' : 'agents'}` }
          : {})
    },
    { id: 'graph', label: 'Graph', icon: graphIcon }
  ]);

  // Reset per-swarm UI state whenever the selected swarm changes (from any source: switcher,
  // syncForChat, titlebar pill) and disarm Stop once the swarm is no longer live.
  $effect(() => {
    const id = swarmStore.selectedSwarmId;
    if (id !== lastSwarmId) {
      lastSwarmId = id;
      confirmingStop = false;
      highlightedMember = null;
      memberFilterRequest = null;
      alertsOpen = false;
    }
    if (!isLive) confirmingStop = false;
  });

  // Track what the user has seen on the Board: everything while it is open; on first sight of a
  // swarm, whatever the Board recorded (or everything, so a freshly opened clank isn't all "unread").
  $effect(() => {
    const id = swarmStore.selectedSwarmId;
    const snap = swarmStore.snapshot;
    const tab = activeTab;
    const latest = latestSeq;
    if (!id || !snap || snap.meta.id !== id) return;
    untrack(() => {
      const prev = seenSeqBySwarm[id];
      if (tab === 'board') {
        if (prev !== latest) seenSeqBySwarm[id] = latest;
      } else if (prev === undefined) {
        const coordinator = snap.members.find((m) => m.name === UI_AUTHOR);
        seenSeqBySwarm[id] = swarmStore.boardReadMark(id) ?? coordinator?.last_read_seq ?? latest;
      }
    });
  });

  // Alerts render without a live region (SWARM-06); announce each new one once instead.
  $effect(() => {
    const newest = panelAlerts.at(-1);
    if (!newest || newest.at <= lastAnnouncedAlertAt) return;
    lastAnnouncedAlertAt = newest.at;
    swarmStore.announce(alertText(newest));
  });

  $effect(() => {
    if (recentAlerts.length <= 1) alertsOpen = false;
  });

  function switcherLabel(s: SwarmMeta): string {
    return `${s.title || s.id} · ${formatSwarmStatusLabel(String(s.status))}`;
  }

  function swarmTitle(id: string): string {
    return swarmStore.allSwarms.find((s) => s.id === id)?.title || id;
  }

  function alertText(a: SwarmAlert): string {
    if (a.kind === 'stall') return `@${a.target} looks stalled${a.reason ? ` — ${a.reason}` : ''}`;
    return `Quota warning for @${a.member} (${a.pool})${a.detail ? ` — ${a.detail}` : ''}`;
  }

  function switchTo(id: string) {
    confirmingStop = false;
    highlightedMember = null;
    if (!id) return;
    if (swarmStore.chatSwarms.some((s) => s.id === id)) void swarmStore.selectSwarm(id);
    else void swarmStore.selectAnySwarm(id);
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
    const statusBadgeEl = document.getElementById(STATUS_BADGE_ID);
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

  function selectSubTab(tab: SwarmSubTab) {
    swarmStore.setActiveSubTab(tab);
  }

  /** A direct tab click opens Members unfiltered rather than replaying an old chip filter. */
  function selectSubTabByUser(tab: SwarmSubTab) {
    if (tab === 'members') memberFilterRequest = null;
    selectSubTab(tab);
  }

  function requestMemberFilter(filter: MemberStateFilter) {
    filterNonce += 1;
    memberFilterRequest = { filter, nonce: filterNonce };
  }

  function goToMember(name: string) {
    highlightedMember = name;
    requestMemberFilter('all');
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
    requestMemberFilter('attention');
    swarmStore.openMembers('attention');
  }

  function showMembersInState(filter: 'working' | 'waiting') {
    highlightedMember = null;
    requestMemberFilter(filter);
    selectSubTab('members');
  }
</script>
{#snippet overviewIcon()}<LayoutDashboard size={12} />{/snippet}
{#snippet boardIcon()}<MessagesSquare size={12} />{/snippet}
{#snippet membersIcon()}<Users size={12} />{/snippet}
{#snippet graphIcon()}<Network size={12} />{/snippet}

{#snippet refreshIcon()}
  <RefreshCw size={13} class={refreshing ? 'swarm-spin' : ''} aria-hidden="true" />
{/snippet}

{#snippet expandToggle()}
  {#if onToggleExpand}
    <IconButton
      ariaLabel={expanded ? 'Collapse to drawer' : 'Expand to workspace'}
      onclick={() => onToggleExpand?.()}
    >
      {#if expanded}
        <Minimize2 size={13} aria-hidden="true" />
      {:else}
        <Maximize2 size={13} aria-hidden="true" />
      {/if}
    </IconButton>
  {/if}
{/snippet}

<div class="swarm-panel" class:expanded>
  <div class="sr-only" role="status" aria-live="polite">{swarmStore.announcement}</div>
  {#if !hasAnyClank}
    {#if onToggleExpand}
      <div class="top-row empty-top">{@render expandToggle()}</div>
    {/if}
    <div class="swarm-scroll">
      {#if swarmStore.listError}
        <Banner tone="error" title="Couldn't load clanks">
          <p class="selectable">{swarmStore.listError}</p>
          {#snippet actions()}
            <Button variant="primary" size="sm" onclick={() => void refreshAll()} disabled={refreshing}>
              Retry
            </Button>
          {/snippet}
        </Banner>
      {:else if swarmStore.loadingList}
        <p class="panel-empty" role="status"><Spinner size={12} /> Loading clanks…</p>
      {:else}
        <div class="empty-wrap">
          <EmptyState
            title="No clanks in this chat"
            description="A clank coordinates live agents — Claude, Gemini and more — that split a task into parallel lanes, coordinate on a shared board, review each other across model families, and report back here in real time."
          >
            {#snippet icon()}<Sparkles size={20} />{/snippet}
            <div class="empty-body">
              <div class="empty-cmd">
                <Terminal size={13} aria-hidden="true" />
                <span>Type <code>/clank</code> followed by your goal in any chat to launch one.</span>
              </div>
              <ul class="empty-points" role="list">
                <li><LayoutDashboard size={12} aria-hidden="true" /> Overview of goal, threads &amp; agents</li>
                <li><MessagesSquare size={12} aria-hidden="true" /> Live board of agent posts</li>
                <li><Network size={12} aria-hidden="true" /> Spawn &amp; mention graph</li>
              </ul>
              {#if otherSwarms.length > 0}
                <label for="swarm-any-switcher" class="empty-label">Open another clank</label>
                <select
                  id="swarm-any-switcher"
                  class="swarm-select"
                  value=""
                  onchange={(e) => switchTo((e.currentTarget as HTMLSelectElement).value)}
                >
                  <option value="" disabled>All clanks…</option>
                  {#each otherSwarms as s (s.id)}
                    <option value={s.id}>{switcherLabel(s)}</option>
                  {/each}
                </select>
              {/if}
            </div>
            {#snippet actions()}
              <Button variant="secondary" size="sm" onclick={() => void refreshAll()} disabled={refreshing}>
                {@render refreshIcon()}
                <span>{refreshing ? 'Refreshing…' : 'Refresh'}</span>
              </Button>
            {/snippet}
          </EmptyState>
        </div>
      {/if}
    </div>
  {:else}
    <div class="swarm-top">
      <div class="top-row">
        <label for="swarm-switcher" class="sr-only">Select clank</label>
        <select
          id="swarm-switcher"
          class="swarm-select"
          value={swarmStore.selectedSwarmId ?? ''}
          onchange={(e) => switchTo((e.currentTarget as HTMLSelectElement).value)}
        >
          {#if !swarmStore.selectedSwarmId}
            <option value="" disabled>Select a clank…</option>
          {/if}
          {#if otherSwarms.length > 0 && swarmStore.chatSwarms.length > 0}
            <optgroup label="This chat">
              {#each swarmStore.chatSwarms as s (s.id)}
                <option value={s.id}>{switcherLabel(s)}</option>
              {/each}
            </optgroup>
          {:else}
            {#each swarmStore.chatSwarms as s (s.id)}
              <option value={s.id}>{switcherLabel(s)}</option>
            {/each}
          {/if}
          {#if otherSwarms.length > 0}
            <optgroup label="All clanks">
              {#each otherSwarms as s (s.id)}
                <option value={s.id}>{switcherLabel(s)}</option>
              {/each}
            </optgroup>
          {/if}
        </select>

        <IconButton ariaLabel="Refresh clank" title="Refresh" onclick={() => void refreshAll()} disabled={refreshing}>
          {@render refreshIcon()}
        </IconButton>

        {@render expandToggle()}

        {#if isLive && !confirmingStop}
          <Button
            bind:el={stopBtn}
            variant="danger"
            size="sm"
            onclick={() => (confirmingStop = true)}
            aria-label="Stop clank"
            title="Stop all agents in this clank"
          >
            <Square size={10} fill="currentColor" aria-hidden="true" />
            <span>Stop</span>
          </Button>
        {/if}
      </div>

      {#if confirmingStop}
        <ConfirmBar
          compact
          message="Stop every agent in this clank?"
          confirmLabel="Stop clank"
          busy={stopping}
          onConfirm={() => void confirmStop()}
          onCancel={() => void cancelStop()}
        />
      {/if}

      {#if meta}
        <div class="status-bar">
          <div class="status-row">
            <Badge
              id={STATUS_BADGE_ID}
              class="status-badge"
              tabindex={-1}
              pill
              tone={statusTone}
            >
              {#if isLive}<ChatStatusIcon status="running" size={11} seed={meta.id} decorative />{/if}
              <span class="sr-only">Clank status:</span>
              {formatSwarmStatusLabel(status)}
            </Badge>
            {#if tasksTotal > 0}
              <span class="progress-pill" title="Tasks done">
                <span class="mini-bar" aria-hidden="true">
                  <span class="mini-fill" style:width={`${Math.round((tasksDone / tasksTotal) * 100)}%`}></span>
                </span>
                {tasksDone}/{tasksTotal} tasks
              </span>
            {/if}

            {#if snapshot && healthTotal > 0}
              <div class="health-chips" role="group" aria-label="Agent health">
                <button
                  type="button"
                  class="health-chip st-working"
                  onclick={() => showMembersInState('working')}
                  aria-label={`${counts.working} working. Show working agents`}
                  title="Show working agents"
                >
                  <ChatStatusIcon
                    status="running"
                    size={11}
                    seed={`${meta.id}:working`}
                    still={counts.working === 0}
                    decorative
                  />
                  {counts.working}
                </button>
                <button
                  type="button"
                  class="health-chip st-waiting"
                  onclick={() => showMembersInState('waiting')}
                  aria-label={`${counts.waiting} waiting. Show waiting agents`}
                  title="Show waiting agents"
                >
                  <span class="st-glyph st-waiting" aria-hidden="true">{SWARM_STATE_GLYPH.waiting}</span>
                  {counts.waiting}
                </button>
                <button
                  type="button"
                  class="health-chip st-attention"
                  class:hot={counts.attention > 0}
                  onclick={showAttention}
                  aria-label={`${counts.attention} need attention. Show them in Members`}
                  title="Show agents needing attention"
                >
                  <span class="st-glyph st-attention" aria-hidden="true">{SWARM_STATE_GLYPH.attention}</span>
                  {counts.attention}
                </button>
              </div>
            {/if}
          </div>

          {#if snapshot && healthTotal > 0}
            <div class="health-bar" role="img" aria-label={`Agent health: ${healthSummary}`}>
              {#each healthSegments as seg (seg.k)}
                <span class="health-seg st-{seg.k}" style:flex-grow={seg.n}></span>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>

    {#if recentAlerts.length > 0 || swarmStore.actionError || swarmStore.snapshotError}
      <div class="alerts" role="region" aria-label="Clank alerts">
        {#if swarmStore.snapshotError}
          <Banner tone="error" compact>
            <span class="selectable">{swarmStore.snapshotError}</span>
            {#snippet actions()}
              <Button variant="ghost" size="xs" onclick={() => void swarmStore.refreshSnapshot()}>Retry</Button>
            {/snippet}
          </Banner>
        {/if}
        {#if swarmStore.actionError}
          <Banner
            tone="error"
            compact
            dismissLabel="Dismiss error"
            onDismiss={() => (swarmStore.actionError = null)}
          >
            <span class="selectable">{swarmStore.actionError}</span>
          </Banner>
        {/if}
        {#if recentAlerts.length > 1}
          <button
            type="button"
            class="alerts-toggle"
            aria-expanded={alertsOpen}
            aria-controls="swarm-alert-list"
            onclick={() => (alertsOpen = !alertsOpen)}
          >
            <AlertTriangle size={13} aria-hidden="true" />
            <span class="alert-text">{recentAlerts.length} alerts</span>
            <span class="chev" class:open={alertsOpen} aria-hidden="true"><ChevronDown size={13} /></span>
          </button>
        {/if}
        {#if recentAlerts.length === 1 || alertsOpen}
          <!-- Plain list items, not Banner: alerts must not be live regions (SWARM-06). -->
          <ul id="swarm-alert-list" class="alert-list" role="list">
            {#each recentAlerts as a (a.at)}
              <li class="alert">
                <AlertTriangle size={13} aria-hidden="true" />
                <span class="alert-text">
                  {#if a.swarm_id !== swarmStore.selectedSwarmId}
                    <strong>{swarmTitle(a.swarm_id)}:</strong>
                  {/if}
                  {alertText(a)}
                </span>
                {#if a.kind === 'stall' && a.swarm_id === swarmStore.selectedSwarmId}
                  <Button variant="ghost" size="xs" onclick={() => goToMember(a.target)}>View</Button>
                {/if}
                <IconButton ariaLabel="Dismiss alert" size="xs" onclick={() => swarmStore.dismissAlert(a.at)}>
                  <X size={12} aria-hidden="true" />
                </IconButton>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}

    <div class="sub-tabs">
      <Tabs
        tabs={subTabs}
        active={activeTab}
        onSelect={selectSubTabByUser}
        ariaLabel="Clank views"
        idPrefix="swarm"
        scrollable
      />
    </div>

    {#key activeTab}
      <div
        id={tabPanelId('swarm', activeTab)}
        role="tabpanel"
        aria-labelledby={tabId('swarm', activeTab)}
        class="swarm-scroll tab-fade"
        class:flush={activeTab === 'board' || activeTab === 'members'}
      >
        {#if !snapshot}
          {#if swarmStore.loadingSnapshot}
            <p class="panel-empty" role="status"><Spinner size={12} /> Loading clank…</p>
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
          <SwarmMembersTab {highlightedMember} filterRequest={memberFilterRequest} onJumpToBoard={goToBoard} />
        {:else}
          <SwarmGraphTab onSelectMember={goToMember} onOpenBoardSeq={goToBoard} />
        {/if}
      </div>
    {/key}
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

  .status-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .status-row :global(.status-badge:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .status-row :global(.status-badge:focus:not(:focus-visible)) {
    outline: none;
  }

  .status-bar {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .health-bar {
    display: flex;
    gap: 2px;
    height: 3px;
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
    margin-left: auto;
    gap: 2px;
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

  .st-glyph {
    display: inline-block;
    width: 1em;
    text-align: center;
    font-size: 10px;
    line-height: 1;
    color: var(--swarm-st-stopped);
  }

  .st-glyph.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-glyph.st-attention {
    color: var(--swarm-st-attention);
  }

  .progress-pill {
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

  .alert,
  .alerts-toggle {
    display: flex;
    gap: 7px;
    padding: 6px 8px;
    border-radius: 7px;
    font-size: 11.5px;
    line-height: 1.4;
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    color: var(--text-primary);
  }

  .alert {
    align-items: flex-start;
  }

  .alert > :global(svg),
  .alerts-toggle > :global(svg) {
    flex-shrink: 0;
    margin-top: 1px;
    color: var(--warning);
  }

  .alerts-toggle {
    align-items: center;
    width: 100%;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }

  .alerts-toggle:hover {
    background: var(--bg-surface-hover);
  }

  .alerts-toggle:focus-visible,
  .swarm-select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .chev {
    display: inline-flex;
    color: var(--text-secondary);
    transition: transform 130ms ease;
  }

  .chev.open {
    transform: rotate(180deg);
  }

  .alert-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
    max-height: 160px;
    overflow-y: auto;
  }

  .alert-text {
    flex: 1;
    min-width: 0;
    word-break: break-word;
  }

  .sub-tabs {
    padding: 0 10px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .sub-tabs :global(.ui-tabs-underline) {
    border-bottom: none;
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

  .tab-fade {
    animation: tab-fade-in 130ms ease-out;
  }

  @keyframes tab-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .empty-top {
    justify-content: flex-end;
    padding: 8px 12px 0;
  }

  .empty-wrap {
    margin: 8px auto 0;
    max-width: 320px;
  }

  .swarm-panel.expanded .empty-wrap {
    max-width: 440px;
  }

  .empty-body {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
    margin-top: 6px;
    text-align: left;
  }

  .empty-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .empty-body .swarm-select {
    flex: none;
    width: 100%;
  }

  .panel-empty {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    margin: 16px 0;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .empty-cmd {
    display: flex;
    align-items: flex-start;
    gap: 7px;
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
    .mini-fill,
    .health-seg,
    .tab-fade,
    .chev,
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
