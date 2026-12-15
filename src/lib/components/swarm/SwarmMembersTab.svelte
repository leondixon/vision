<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { ChevronRight, Copy, Check } from 'lucide-svelte';
  import { registerEscapeLayer } from '../../escapeStack';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import RobotAvatar from '../RobotAvatar.svelte';
  import {
    swarmStore,
    relativeTime,
    lastActiveAt,
    parseQuotaPct,
    quotaLevel,
    swarmUrgency,
    SWARM_STATE_GLYPH,
    SWARM_STATE_LABEL
  } from '../../stores/swarm.svelte';
  import type {
    SwarmMember,
    SwarmModelFamily,
    SwarmModelInfo,
    SwarmQuotaPoolStatus,
    SwarmVisualState,
    SwarmWorkspaceMode
  } from '../../swarmTypes';

  type StateFilter = 'all' | 'working' | 'waiting' | 'attention';

  interface Props {
    highlightedMember?: string | null;
    onJumpToBoard?: (member: string) => void;
    /** Header health chips ask for a state filter; a new `nonce` re-applies the same filter. */
    filterRequest?: { filter: StateFilter; nonce: number } | null;
  }
  let { highlightedMember = null, onJumpToBoard, filterRequest = null }: Props = $props();

  // ---------------------------------------------------------------------------
  // Derived data
  // ---------------------------------------------------------------------------

  const snapshot = $derived(swarmStore.snapshot);
  const allMembers = $derived(snapshot?.members ?? []);
  const catalog = $derived(swarmStore.modelsCatalog);
  const models = $derived(catalog?.models ?? []);
  const pools = $derived(catalog?.pools ?? []);
  const swarmStatus = $derived(snapshot?.meta.status ?? swarmStore.activeSwarmMeta?.status ?? 'live');
  const isFinished = $derived(swarmStatus === 'stopped' || swarmStatus === 'done');
  const finishedReason = $derived(
    swarmStatus === 'done' ? 'Clank finished — no new clankers can join' : 'Clank stopped — no new clankers can join'
  );

  let includeKilled = $state(false);
  let stateFilter = $state<StateFilter>('all');
  let expanded = $state<Record<string, boolean>>({});

  const FILTERS: { id: StateFilter; label: string; glyph: SwarmVisualState | null }[] = [
    { id: 'all', label: 'All', glyph: null },
    { id: 'working', label: 'Working', glyph: 'working' },
    { id: 'waiting', label: 'Waiting', glyph: 'waiting' },
    { id: 'attention', label: 'Attention', glyph: 'attention' }
  ];

  // swarmStore.membersFilter only models all/attention (Overview + header), so mirror just those.
  function setFilter(next: StateFilter) {
    stateFilter = next;
    const storeFilter = next === 'attention' ? 'attention' : 'all';
    if (swarmStore.membersFilter !== storeFilter) swarmStore.membersFilter = storeFilter;
  }

  let lastFilterNonce: number | null = null;
  $effect(() => {
    const req = filterRequest;
    if (!req || req.nonce === lastFilterNonce) return;
    lastFilterNonce = req.nonce;
    untrack(() => setFilter(req.filter));
  });

  $effect(() => {
    const storeFilter = swarmStore.membersFilter;
    untrack(() => {
      if (storeFilter === 'attention') stateFilter = 'attention';
      else if (stateFilter === 'attention') stateFilter = 'all';
    });
  });

  let lastSwarmId: string | null = swarmStore.selectedSwarmId;
  $effect(() => {
    const id = swarmStore.selectedSwarmId;
    if (id === lastSwarmId) return;
    lastSwarmId = id;
    untrack(() => {
      setFilter('all');
      expanded = {};
      addOpen = false;
      switchOpenFor = null;
      confirmKillFor = null;
    });
  });

  function isExpanded(name: string): boolean {
    return expanded[name] === true;
  }

  function toggleExpanded(name: string) {
    const next = !isExpanded(name);
    expanded = { ...expanded, [name]: next };
    if (!next) {
      if (switchOpenFor === name) switchOpenFor = null;
      if (confirmKillFor === name) confirmKillFor = null;
    }
  }

  const counts = $derived(swarmStore.memberCounts);
  const headSeq = $derived(snapshot?.meta.head_seq ?? 0);

  const workers = $derived(allMembers.filter((m) => m.name !== 'coordinator'));
  const coordinatorMember = $derived(allMembers.find((m) => m.name === 'coordinator') ?? null);
  // Urgency first so the member that needs a human is always on top; stable within a bucket.
  const sortedWorkers = $derived(
    workers
      .map((m, i) => ({ m, i, u: swarmUrgency(swarmStore.visualState(m)) }))
      .sort((a, b) => a.u - b.u || a.i - b.i)
      .map((x) => x.m)
  );
  function matchesFilter(m: SwarmMember, f: StateFilter): boolean {
    if (f === 'attention') return swarmStore.attention(m) !== null;
    if (f === 'working' || f === 'waiting') return swarmStore.visualState(m) === f;
    return includeKilled || m.state !== 'killed';
  }
  const visibleWorkers = $derived(sortedWorkers.filter((m) => matchesFilter(m, stateFilter)));
  const killedCount = $derived(counts.killed);
  const liveWorkerCount = $derived(workers.length - killedCount);

  function filterCount(f: StateFilter): number {
    if (f === 'all') return liveWorkerCount;
    return counts[f];
  }

  function shortModel(member: SwarmMember): string {
    const info = models.find((m) => m.id === member.model && m.backend === member.backend);
    return info?.display_name || member.model || 'default';
  }

  function teamCard(name: string) {
    return snapshot?.overview.team.find((t) => t.name === name) ?? null;
  }

  function oneLine(m: SwarmMember, reason: string | null): string {
    if (reason) return reason;
    if (m.activity?.detail) return m.activity.kind ? `${m.activity.kind}: ${m.activity.detail}` : m.activity.detail;
    return teamCard(m.name)?.summary || m.role || '';
  }
  const coordinatorPosts = $derived((snapshot?.board ?? []).filter((m) => m.author === 'coordinator').length);

  function modelKey(m: Pick<SwarmModelInfo, 'backend' | 'id'>): string {
    return `${m.backend}::${m.id}`;
  }

  function modelByKey(key: string): SwarmModelInfo | undefined {
    return models.find((m) => modelKey(m) === key);
  }

  function modelOptionLabel(m: SwarmModelInfo): string {
    const quota = m.quota_remaining ? ` · ${m.quota_remaining} left` : '';
    return `${m.display_name || m.id} · ${m.backend}${m.available ? quota : ' · unavailable'}`;
  }

  function poolFor(member: SwarmMember): SwarmQuotaPoolStatus | null {
    const info = models.find((m) => m.id === member.model && m.backend === member.backend);
    if (!info?.pool) return null;
    return pools.find((p) => p.pool === info.pool) ?? null;
  }

  function behindBy(member: SwarmMember): number {
    return Math.max(0, headSeq - (member.last_read_seq ?? 0));
  }

  function modelLabel(member: SwarmMember): string {
    const info = models.find((m) => m.id === member.model && m.backend === member.backend);
    const name = info?.display_name || member.model || 'default';
    return member.effort && !name.toLowerCase().includes(member.effort.toLowerCase())
      ? `${name} · ${member.effort}`
      : name;
  }

  // ---------------------------------------------------------------------------
  // Models catalog
  // ---------------------------------------------------------------------------

  let copiedFor = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  onMount(() => {
    if (!swarmStore.modelsCatalog && !swarmStore.loadingModels) void swarmStore.refreshModels(true);
    return () => {
      if (copiedTimer) clearTimeout(copiedTimer);
    };
  });

  async function copyPath(name: string, path: string) {
    try {
      await navigator.clipboard.writeText(path);
    } catch (e) {
      swarmStore.announce(`Couldn't copy path: ${e instanceof Error ? e.message : String(e)}`);
      return;
    }
    copiedFor = name;
    swarmStore.announce('Workspace path copied');
    if (copiedTimer) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => {
      copiedTimer = null;
      copiedFor = null;
    }, 1500);
  }

  // ---------------------------------------------------------------------------
  // Highlighting
  // ---------------------------------------------------------------------------

  let flashName = $state<string | null>(null);

  $effect(() => {
    const name = highlightedMember;
    if (!name) {
      flashName = null;
      return;
    }
    // Only re-run when the highlighted member changes, not on every live snapshot update.
    untrack(() => {
      const target = allMembers.find((m) => m.name === name);
      if (target?.state === 'killed' && !includeKilled) includeKilled = true;
      if (target && name !== 'coordinator' && !matchesFilter(target, stateFilter)) setFilter('all');
      expanded = { ...expanded, [name]: true };
      flashName = name;
    });
    void focusCard(name);
  });

  // ---------------------------------------------------------------------------
  // Add worker form
  // ---------------------------------------------------------------------------

  let addOpen = $state(false);
  let addName = $state('');
  let addRole = $state('');
  let addModelKey = $state('');
  let addWorkspace = $state<SwarmWorkspaceMode>('share');
  let addBrief = $state('');
  let adding = $state(false);
  let addError = $state<string | null>(null);
  let addNameEl = $state<HTMLInputElement | null>(null);
  let addToggleEl = $state<HTMLButtonElement | null>(null);
  let toolbarEl = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (!addOpen) return;
    return untrack(() =>
      registerEscapeLayer('swarm-members-add-form', () =>
        untrack(() => {
          addOpen = false;
          addError = null;
          void tick().then(() => addToggleEl?.focus());
        })
      )
    );
  });

  const NAME_RE = /^[a-z0-9][a-z0-9_-]{0,23}$/;
  const trimmedAddName = $derived(addName.trim());
  const addNameInvalid = $derived(trimmedAddName.length > 0 && !NAME_RE.test(trimmedAddName));
  const addNameTaken = $derived(allMembers.some((m) => m.name === trimmedAddName) || trimmedAddName === 'coordinator');
  const canSubmitAdd = $derived(
    !adding && !isFinished && NAME_RE.test(trimmedAddName) && !addNameTaken && addBrief.trim().length > 0
  );

  async function toggleAdd() {
    if (isFinished) return;
    addOpen = !addOpen;
    addError = null;
    if (addOpen) {
      await tick();
      addNameEl?.focus();
    }
  }

  function resetAdd() {
    addName = '';
    addRole = '';
    addModelKey = '';
    addWorkspace = 'share';
    addBrief = '';
    addError = null;
  }

  async function submitAdd() {
    if (!canSubmitAdd) return;
    adding = true;
    addError = null;
    const model = addModelKey ? modelByKey(addModelKey) : undefined;
    try {
      const res = await swarmStore.addMember({
        name: trimmedAddName,
        brief: addBrief.trim(),
        role: addRole.trim() || undefined,
        model: model?.id,
        backend: model?.backend,
        effort: model?.effort ?? undefined,
        workspace: addWorkspace,
        added_by: 'coordinator'
      });
      if (res) {
        const name = res.members[0]?.name ?? trimmedAddName;
        resetAdd();
        addOpen = false;
        if (stateFilter !== 'all') setFilter('all');
        await focusCard(name, true);
        swarmStore.announce(`@${name} added`);
      } else {
        // Shown inline in the form only, so the panel alert strip doesn't repeat it.
        addError = swarmStore.actionError ?? 'Failed to add clanker';
        swarmStore.actionError = null;
      }
    } finally {
      adding = false;
    }
  }

  async function focusCard(name: string, flash = false) {
    await tick();
    const el = document.getElementById(`swarm-member-${name}`);
    if (!el) return false;
    if (flash) flashName = name;
    const reduce = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
    el.scrollIntoView({ behavior: reduce ? 'auto' : 'smooth', block: 'nearest' });
    document.getElementById(`swarm-member-btn-${name}`)?.focus({ preventScroll: true });
    return true;
  }

  async function closeAdd() {
    resetAdd();
    addOpen = false;
    await tick();
    addToggleEl?.focus();
  }

  // ---------------------------------------------------------------------------
  // Per-member actions
  // ---------------------------------------------------------------------------

  let switchOpenFor = $state<string | null>(null);
  let switchChoice = $state('');
  let confirmKillFor = $state<string | null>(null);
  let pending = $state<Record<string, boolean>>({});

  $effect(() => {
    const name = switchOpenFor;
    if (!name) return;
    return untrack(() =>
      registerEscapeLayer('swarm-members-switch-form', () =>
        untrack(() => {
          switchOpenFor = null;
          void tick().then(() =>
            document.querySelector<HTMLButtonElement>(`[data-switch-btn="${CSS.escape(name)}"]`)?.focus()
          );
        })
      )
    );
  });

  $effect(() => {
    const name = confirmKillFor;
    if (!name) return;
    return untrack(() =>
      registerEscapeLayer('swarm-members-kill-confirm', () =>
        untrack(() => {
          if (pending[name]) return false;
          void cancelKill(name);
        })
      )
    );
  });

  // An out-of-quota member can't make progress anyway, so let it switch even mid-"working".
  function canSwitch(m: SwarmMember): boolean {
    if (models.length === 0 || m.state === 'killed') return false;
    return m.state === 'waiting' || m.state === 'stopped' || m.quota_exhausted;
  }

  async function openSwitch(m: SwarmMember, forceOpen = false) {
    confirmKillFor = null;
    if (switchOpenFor === m.name && !forceOpen) {
      switchOpenFor = null;
      return;
    }
    const current = models.find((x) => x.id === m.model && x.backend === m.backend);
    const firstOther = models.find((x) => x.available && modelKey(x) !== (current ? modelKey(current) : ''));
    switchChoice = firstOther ? modelKey(firstOther) : '';
    switchOpenFor = m.name;
    expanded = { ...expanded, [m.name]: true };
    await tick();
    document.getElementById(`swarm-switch-select-${m.name}`)?.focus();
  }

  async function applySwitch(m: SwarmMember) {
    const info = modelByKey(switchChoice);
    if (!info) return;
    pending = { ...pending, [m.name]: true };
    try {
      const ok = await swarmStore.changeMemberModel(
        m.name,
        info.id,
        info.backend,
        info.effort ?? undefined,
        'Switched from Roger UI'
      );
      if (ok) {
        switchOpenFor = null;
        swarmStore.announce(`@${m.name} switched to ${info.display_name || info.id}`);
        await focusCard(m.name);
      }
    } finally {
      pending = { ...pending, [m.name]: false };
    }
  }

  async function askKill(m: SwarmMember) {
    switchOpenFor = null;
    confirmKillFor = m.name;
    // Move focus to the safe choice (Cancel) so keyboard users land in the confirmation.
    await tick();
    document.querySelector<HTMLButtonElement>(`[data-kill-cancel="${CSS.escape(m.name)}"]`)?.focus();
  }

  async function confirmKill(m: SwarmMember) {
    // Pick the landing spot before the card unmounts: next card, else previous, else toolbar.
    const order = visibleWorkers.filter((w) => w.state !== 'killed').map((w) => w.name);
    const idx = order.indexOf(m.name);
    const nextName = order[idx + 1] ?? order[idx - 1] ?? null;
    pending = { ...pending, [m.name]: true };
    let ok = false;
    try {
      ok = await swarmStore.killMember(m.name);
      confirmKillFor = null;
    } finally {
      pending = { ...pending, [m.name]: false };
    }
    if (!ok) {
      await tick();
      document.querySelector<HTMLButtonElement>(`[data-kill-btn="${CSS.escape(m.name)}"]`)?.focus();
      return;
    }
    swarmStore.announce(`@${m.name} killed`);
    const landed = nextName ? await focusCard(nextName) : false;
    if (!landed) (isFinished ? toolbarEl : (addToggleEl ?? toolbarEl))?.focus();
  }

  async function cancelKill(name: string) {
    confirmKillFor = null;
    await tick();
    document.querySelector<HTMLButtonElement>(`[data-kill-btn="${CSS.escape(name)}"]`)?.focus();
  }

  // ---------------------------------------------------------------------------
  // Formatting
  // ---------------------------------------------------------------------------

  function fmtTokens(n: number): string {
    if (!Number.isFinite(n) || n < 1000) return String(Math.max(0, Math.round(n || 0)));
    if (n < 1_000_000) return `${(n / 1000).toFixed(n < 10_000 ? 1 : 0).replace(/\.0$/, '')}k`;
    return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
  }

  function fmtCost(n: number): string {
    return n < 0.01 ? '<$0.01' : `$${n.toFixed(2)}`;
  }

  const FAMILY_LABEL: Record<SwarmModelFamily, string> = {
    claude: 'Claude',
    gemini: 'Gemini',
    grok: 'Grok',
    other: 'Other'
  };

  function meterLabel(label: string, raw: string | null): string {
    return raw ? `${label} ${raw} left` : `${label} unknown`;
  }

  function poolSummary(p: { five_hour_remaining: string | null; weekly_remaining: string | null }): string {
    const parts: string[] = [];
    if (p.five_hour_remaining) parts.push(`5h ${p.five_hour_remaining}`);
    if (p.weekly_remaining) parts.push(`wk ${p.weekly_remaining}`);
    return parts.length ? parts.join(' · ') : 'live';
  }

  function poolTitle(p: {
    pool: string;
    five_hour_resets: string | null;
    weekly_resets: string | null;
    exhausted: boolean;
  }): string {
    const parts = [p.pool];
    if (p.exhausted) parts.push('exhausted');
    if (p.five_hour_resets) parts.push(`5h resets ${p.five_hour_resets}`);
    if (p.weekly_resets) parts.push(`weekly resets ${p.weekly_resets}`);
    return parts.join(' — ');
  }
</script>

{#snippet stateGlyph(v: SwarmVisualState | 'live', seed?: string, still = false)}
  {#if v === 'working' || v === 'live'}
    <ChatStatusIcon status="running" size={12} {seed} {still} decorative />
  {:else}
    <span class="st-glyph st-{v}" aria-hidden="true">{SWARM_STATE_GLYPH[v]}</span>
  {/if}
{/snippet}

{#snippet inspectPath(name: string, path: string)}
  <div class="path-row">
    <code class="path" title={path}>{path}</code>
    <button
      type="button"
      class="btn ghost small"
      aria-label={copiedFor === name ? 'Copied workspace path' : `Copy path of ${name === 'coordinator' ? 'AI Coordinator' : `@${name}`} workspace`}
      onclick={() => copyPath(name, path)}
    >
      {#if copiedFor === name}
        <Check size={12} aria-hidden="true" /> Copied
      {:else}
        <Copy size={12} aria-hidden="true" /> Copy path
      {/if}
    </button>
  </div>
{/snippet}

{#snippet meters(p: SwarmQuotaPoolStatus)}
  {@const five = p.exhausted ? 0 : parseQuotaPct(p.five_hour_remaining)}
  {@const week = p.exhausted ? 0 : parseQuotaPct(p.weekly_remaining)}
  <span class="meters" aria-hidden="true">
    <span class="meter lvl-{quotaLevel(five)}"><span class="meter-fill" style:width={`${five ?? 100}%`}></span></span>
    <span class="meter lvl-{quotaLevel(week)}"><span class="meter-fill" style:width={`${week ?? 100}%`}></span></span>
  </span>
{/snippet}

<div class="members-tab">
  <!-- Quota pools strip -->
  <section class="pools" aria-label="Quota pools">
    {#if pools.length > 0}
      <ul class="pool-list" role="list">
        {#each pools as p (p.pool)}
          <li class="pool-pill" class:exhausted={p.exhausted} title={poolTitle(p)}>
            {@render meters(p)}
            <span class="pool-name">{p.pool}</span>
            <span class="pool-val" aria-hidden="true">{p.exhausted ? 'exhausted' : poolSummary(p)}</span>
            <span class="sr-only">
              {p.exhausted ? 'exhausted' : `${meterLabel('5 hour', p.five_hour_remaining)}, ${meterLabel('weekly', p.weekly_remaining)}`}
            </span>
          </li>
        {/each}
      </ul>
    {:else if swarmStore.loadingModels}
      <p class="pools-note" role="status">Loading quota pools…</p>
    {:else if swarmStore.modelsError}
      <p class="pools-note err">
        {swarmStore.modelsError}
        <button type="button" class="link-btn" onclick={() => swarmStore.refreshModels(true)}>Retry</button>
      </p>
    {:else}
      <p class="pools-note">No quota data</p>
    {/if}
    <button
      type="button"
      class="icon-btn"
      aria-label="Refresh models and quota"
      title="Refresh models and quota"
      disabled={swarmStore.loadingModels}
      onclick={() => swarmStore.refreshModels(true)}
    >
      <svg class:spinning={swarmStore.loadingModels} width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
        <path d="M21 12a9 9 0 1 1-2.64-6.36L21 8" /><path d="M21 3v5h-5" />
      </svg>
    </button>
  </section>

  <!-- Toolbar -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="toolbar" bind:this={toolbarEl} tabindex="-1" role="group" aria-label="Members toolbar">
    <div class="filters" role="group" aria-label="Filter members by state">
      {#each FILTERS as f (f.id)}
        <button
          type="button"
          class="filter-chip f-{f.id}"
          class:on={stateFilter === f.id}
          aria-pressed={stateFilter === f.id}
          onclick={() => setFilter(stateFilter === f.id && f.id !== 'all' ? 'all' : f.id)}
        >
          {#if f.glyph}{@render stateGlyph(f.glyph, `filter:${f.id}`, f.glyph === 'working' && counts.working === 0)}{/if}
          {f.label}
          <span class="filter-n">{filterCount(f.id)}</span>
        </button>
      {/each}
    </div>
    <label class="toggle">
      <input type="checkbox" bind:checked={includeKilled} disabled={stateFilter !== 'all'} />
      Show killed{killedCount > 0 ? ` (${killedCount})` : ''}
    </label>
    <button
      bind:this={addToggleEl}
      type="button"
      class="btn primary small"
      aria-disabled={isFinished}
      aria-describedby={isFinished ? 'swarm-add-disabled-reason' : undefined}
      title={isFinished ? finishedReason : undefined}
      aria-expanded={isFinished ? undefined : addOpen}
      aria-controls={addOpen ? 'swarm-add-worker-form' : undefined}
      onclick={toggleAdd}
    >
      {addOpen ? 'Close' : '+ Add clanker'}
    </button>
    {#if isFinished}
      <span id="swarm-add-disabled-reason" class="sr-only">{finishedReason}</span>
    {/if}
  </div>

  <!-- Add worker form -->
  {#if addOpen && !isFinished}
    <form
      id="swarm-add-worker-form"
      class="add-form"
      aria-label="Add clanker"
      onsubmit={(e) => {
        e.preventDefault();
        void submitAdd();
      }}
    >
      <div class="form-row two">
        <div class="field">
          <label for="swarm-add-name">Name</label>
          <input
            id="swarm-add-name"
            bind:this={addNameEl}
            bind:value={addName}
            placeholder="ui-lane"
            autocomplete="off"
            spellcheck="false"
            required
            aria-invalid={addNameInvalid || addNameTaken}
            aria-describedby="swarm-add-name-hint"
          />
          <span id="swarm-add-name-hint" class="hint" class:err={addNameInvalid || addNameTaken}>
            {addNameTaken ? 'Name already in use' : addNameInvalid ? 'Lowercase a-z, 0-9, - or _' : 'Lowercase, ≤24 chars'}
          </span>
        </div>
        <div class="field">
          <label for="swarm-add-role">Role</label>
          <input id="swarm-add-role" bind:value={addRole} placeholder="Frontend author" autocomplete="off" />
        </div>
      </div>
      <div class="form-row two">
        <div class="field">
          <label for="swarm-add-model">Model</label>
          <select id="swarm-add-model" bind:value={addModelKey}>
            <option value="">Default model</option>
            {#each models as m (modelKey(m))}
              <option value={modelKey(m)}>{modelOptionLabel(m)}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="swarm-add-workspace">Workspace</label>
          <select id="swarm-add-workspace" bind:value={addWorkspace}>
            <option value="share">share — own working copy</option>
            <option value="inherit">inherit — coordinator's</option>
            <option value="branch">branch — isolated clone</option>
          </select>
        </div>
      </div>
      <div class="field">
        <label for="swarm-add-brief">Brief</label>
        <textarea
          id="swarm-add-brief"
          bind:value={addBrief}
          rows="4"
          required
          placeholder="What this clanker owns and what done looks like…"
        ></textarea>
      </div>
      {#if addError}
        <p class="banner error" role="alert">{addError}</p>
      {/if}
      <div class="form-actions">
        <button type="button" class="btn ghost small" onclick={() => void closeAdd()}>Cancel</button>
        <button type="submit" class="btn primary small" disabled={!canSubmitAdd}>
          {adding ? 'Adding…' : 'Add clanker'}
        </button>
      </div>
    </form>
  {/if}

  <!-- Member rows -->
  <ul class="rows" role="list" aria-label="Clank members">
    <!-- Coordinator -->
    {#if stateFilter === 'all'}
      {@const coordOpen = isExpanded('coordinator')}
      {@const coordState = coordinatorMember?.state ?? (isFinished ? 'stopped' : 'live')}
      {@const coordAv = swarmStore.memberAvatar('coordinator')}
      <li id="swarm-member-coordinator" class="row coordinator" class:open={coordOpen} class:highlight={flashName === 'coordinator'}>
        <button
          id="swarm-member-btn-coordinator"
          type="button"
          class="row-main"
          aria-expanded={coordOpen}
          aria-controls={coordOpen ? 'swarm-member-panel-coordinator' : undefined}
          onclick={() => toggleExpanded('coordinator')}
        >
          <ChevronRight class="chev" size={12} aria-hidden="true" />
          {@render stateGlyph(coordState, 'coordinator')}
          <RobotAvatar
            avatar={coordAv.avatar}
            accent={coordAv.accent}
            hueRotate={coordAv.hueRotate}
            saturate={coordAv.saturate}
            name="AI Coordinator"
            size={20}
            rounded="rounded"
          />
          <span class="row-name">AI Coordinator</span>
          <span class="row-model">{coordinatorMember ? shortModel(coordinatorMember) : 'orchestrator'}</span>
          <span class="row-activity">
            {coordinatorMember?.activity?.detail || coordinatorMember?.role || 'Orchestrates the clank'}
          </span>
          <span class="row-ago">{coordinatorPosts} posts</span>
          <span class="sr-only">, Status: {isFinished ? swarmStatus : 'live'}</span>
        </button>
        {#if coordOpen}
          <div id="swarm-member-panel-coordinator" class="row-panel">
            <div class="stats">
              <span>{coordinatorPosts} board post{coordinatorPosts === 1 ? '' : 's'}</span>
              <span aria-hidden="true">·</span>
              <span>{liveWorkerCount} active clanker{liveWorkerCount === 1 ? '' : 's'}</span>
            </div>
            {#if onJumpToBoard}
              <div class="actions">
                <button type="button" class="btn ghost small" onclick={() => onJumpToBoard?.('coordinator')}>
                  Board posts
                </button>
              </div>
            {/if}
            {#if coordinatorMember?.workspace_path}
              {@render inspectPath('coordinator', coordinatorMember.workspace_path)}
            {/if}
          </div>
        {/if}
      </li>
    {/if}

    {#each visibleWorkers as m (m.name)}
      {@const vs = swarmStore.visualState(m)}
      {@const reason = swarmStore.attention(m)}
      {@const activeIso = lastActiveAt(m)}
      {@const ago = relativeTime(activeIso, swarmStore.nowMs)}
      {@const pool = poolFor(m)}
      {@const behind = behindBy(m)}
      {@const open = isExpanded(m.name)}
      {@const card = teamCard(m.name)}
      {@const brief = snapshot?.plan.tasks[m.name] ?? ''}
      {@const av = swarmStore.memberAvatar(m.name)}
      <li
        id={`swarm-member-${m.name}`}
        class="row"
        class:open
        class:highlight={flashName === m.name}
        class:killed={m.state === 'killed'}
        class:attention={vs === 'attention'}
      >
        <button
          id={`swarm-member-btn-${m.name}`}
          type="button"
          class="row-main"
          aria-expanded={open}
          aria-controls={open ? `swarm-member-panel-${m.name}` : undefined}
          onclick={() => toggleExpanded(m.name)}
        >
          <ChevronRight class="chev" size={12} aria-hidden="true" />
          {@render stateGlyph(vs, m.name)}
          <RobotAvatar
            avatar={av.avatar}
            accent={av.accent}
            hueRotate={av.hueRotate}
            saturate={av.saturate}
            name={m.name}
            size={20}
            rounded="rounded"
          />
          <span class="row-name">@{m.name}</span>
          <span class="row-model" title={`${FAMILY_LABEL[m.family]} · ${m.backend} · ${m.model}`}>{shortModel(m)}</span>
          <span class="row-activity" class:attn={!!reason} class:live={vs === 'working' && !reason}>{oneLine(m, reason)}</span>
          <span class="row-ago">{ago || '—'}</span>
          <span class="sr-only">, {SWARM_STATE_LABEL[m.state]}{reason ? `, needs attention: ${reason}` : ''}</span>
        </button>

        {#if open}
          <div id={`swarm-member-panel-${m.name}`} class="row-panel">
            {#if m.quota_exhausted}
              <div class="banner warn">
                <span>Quota exhausted — switch model to continue.</span>
                {#if canSwitch(m)}
                  <button
                    type="button"
                    class="btn primary small"
                    aria-controls={switchOpenFor === m.name ? `swarm-switch-${m.name}` : undefined}
                    aria-expanded={switchOpenFor === m.name}
                    disabled={pending[m.name]}
                    onclick={() => openSwitch(m, true)}
                  >Switch model</button>
                {/if}
              </div>
            {/if}
            {#if m.last_error}
              <p class="banner error" title={m.last_error}>{m.last_error}</p>
            {/if}

            <div class="badges">
              <span class="state-label st-{m.state}">{SWARM_STATE_LABEL[m.state]}</span>
              <span class={`pill fam-${m.family}`} title={`${FAMILY_LABEL[m.family]} · ${m.backend} · ${m.model}`}>
                {m.backend} · {modelLabel(m)}
              </span>
              {#if pool}
                <span class="pill pool-chip" class:exhausted={pool.exhausted} title={poolTitle(pool)}>
                  {@render meters(pool)}
                  <span aria-hidden="true">{pool.pool}</span>
                  <span class="sr-only">
                    Quota pool {pool.pool}: {pool.exhausted ? 'exhausted' : `${meterLabel('5 hour', pool.five_hour_remaining)}, ${meterLabel('weekly', pool.weekly_remaining)}`}
                  </span>
                </span>
              {/if}
              {#if m.git_branch}
                <span class="pill branch" title={m.git_branch}>{m.git_branch}</span>
              {/if}
            </div>

            <div class="stats">
              {#if ago && activeIso}
                <span>last active <time datetime={activeIso} title={new Date(activeIso).toLocaleString()}>{ago}</time></span>
              {:else}
                <span>no activity yet</span>
              {/if}
              {#if m.state !== 'killed' && behind > 0}
                <span aria-hidden="true">·</span>
                <span class="behind" class:warn={behind > 10} title={`Read up to #${m.last_read_seq} of #${headSeq}`}>
                  behind by {behind} post{behind === 1 ? '' : 's'}
                </span>
              {/if}
              {#if m.usage && m.usage.turns > 0}
                <span aria-hidden="true">·</span>
                <span>{m.usage.turns} turn{m.usage.turns === 1 ? '' : 's'}</span>
                <span><span aria-hidden="true">↑</span><span class="sr-only">input tokens</span> {fmtTokens(m.usage.input_tokens)}</span>
                <span><span aria-hidden="true">↓</span><span class="sr-only">output tokens</span> {fmtTokens(m.usage.output_tokens)}</span>
                {#if m.usage.cost_usd > 0}
                  <span aria-hidden="true">·</span>
                  <span title="Cost">{fmtCost(m.usage.cost_usd)}</span>
                {/if}
              {/if}
            </div>

            <div class="actions">
              {#if m.state !== 'killed' && confirmKillFor === m.name}
                <div class="confirm" role="group" aria-label={`Confirm killing @${m.name}`}>
                  <span class="confirm-text">Kill @{m.name} and delete its workspace?</span>
                  <button
                    type="button"
                    class="btn danger small"
                    disabled={pending[m.name]}
                    onclick={() => confirmKill(m)}
                  >{pending[m.name] ? 'Killing…' : 'Confirm kill'}</button>
                  <button
                    type="button"
                    class="btn ghost small"
                    data-kill-cancel={m.name}
                    onclick={() => cancelKill(m.name)}>Cancel</button
                  >
                </div>
              {:else}
                {#if m.state !== 'killed'}
                  <button
                    type="button"
                    class="btn ghost small"
                    data-switch-btn={m.name}
                    aria-expanded={switchOpenFor === m.name}
                    aria-controls={switchOpenFor === m.name ? `swarm-switch-${m.name}` : undefined}
                    disabled={!canSwitch(m) || pending[m.name]}
                    title={canSwitch(m) ? 'Switch model' : 'Only waiting or stopped clankers can switch model'}
                    onclick={() => openSwitch(m)}
                  >Switch model</button>
                {/if}
                {#if onJumpToBoard}
                  <button type="button" class="btn ghost small" onclick={() => onJumpToBoard?.(m.name)}>Board posts</button>
                {/if}
                {#if m.state !== 'killed'}
                  <button
                    type="button"
                    class="btn ghost small danger-text"
                    data-kill-btn={m.name}
                    aria-label={`Kill @${m.name}`}
                    disabled={pending[m.name]}
                    onclick={() => askKill(m)}
                  >Kill</button>
                {/if}
              {/if}
            </div>

            {#if switchOpenFor === m.name && canSwitch(m)}
              <div id={`swarm-switch-${m.name}`} class="switch-row">
                <label class="sr-only" for={`swarm-switch-select-${m.name}`}>New model for @{m.name}</label>
                <select id={`swarm-switch-select-${m.name}`} bind:value={switchChoice}>
                  {#each models as opt (modelKey(opt))}
                    <option
                      value={modelKey(opt)}
                      disabled={opt.id === m.model && opt.backend === m.backend}
                    >{modelOptionLabel(opt)}{opt.id === m.model && opt.backend === m.backend ? ' (current)' : ''}</option>
                  {/each}
                </select>
                <button
                  type="button"
                  class="btn primary small"
                  disabled={!switchChoice || pending[m.name]}
                  onclick={() => applySwitch(m)}
                >{pending[m.name] ? 'Switching…' : 'Apply'}</button>
                <button type="button" class="btn ghost small" onclick={() => (switchOpenFor = null)}>Cancel</button>
              </div>
            {/if}

            <section class="inspect" aria-labelledby={`swarm-inspect-${m.name}`}>
              <h4 id={`swarm-inspect-${m.name}`} class="inspect-title">Inspect</h4>
              <dl class="inspect-list">
                {#if m.role}
                  <dt>Role</dt>
                  <dd>{m.role}</dd>
                {/if}
                <dt>Brief</dt>
                <dd class="brief">{brief || 'No brief recorded in the plan.'}</dd>
                {#if card?.summary}
                  <dt>Summary</dt>
                  <dd>{card.summary}</dd>
                {/if}
                <dt>Recent activity</dt>
                <dd>
                  {#if m.activity}
                    <span class="act-kind">{m.activity.kind}</span>
                    <span class="act-detail">{m.activity.detail}</span>
                    {#if m.activity.updated_at}
                      <time class="act-time" datetime={m.activity.updated_at}>
                        {relativeTime(m.activity.updated_at, swarmStore.nowMs)}
                      </time>
                    {/if}
                  {:else}
                    None yet
                  {/if}
                </dd>
                <dt>Workspace</dt>
                <dd>{m.workspace_mode}{m.git_branch ? ` · ${m.git_branch}` : ''}</dd>
              </dl>
              {#if m.workspace_path}
                {@render inspectPath(m.name, m.workspace_path)}
              {/if}
            </section>
          </div>
        {/if}
      </li>
    {:else}
      <li class="empty">
        {#if snapshot && stateFilter !== 'all'}
          {stateFilter === 'attention' ? 'Nothing needs attention right now.' : `No ${stateFilter} clankers.`}
          <button type="button" class="link-btn" onclick={() => setFilter('all')}>Show all members</button>
        {:else if !snapshot}
          {swarmStore.loadingSnapshot ? 'Loading members…' : 'No clank selected'}
        {:else if workers.length > 0}
          All clankers are killed. Toggle “Show killed” to see them.
        {:else}
          No clankers yet.{isFinished ? '' : ' Use “+ Add clanker” to bring one in.'}
        {/if}
      </li>
    {/each}
  </ul>
</div>

<style>
  .members-tab {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px 12px 16px;
    height: 100%;
    min-height: 0;
    overflow-y: auto;
    font-family: var(--font-sans);
    color: var(--text-primary);
  }

  /* ---- Pools ---- */
  .pools {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .pool-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    flex: 1;
    min-width: 0;
  }

  .meters {
    display: inline-flex;
    flex-direction: column;
    gap: 2px;
    width: 26px;
    flex-shrink: 0;
  }

  .meter {
    display: block;
    height: 3px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    overflow: hidden;
  }

  .meter-fill {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--text-muted);
  }

  .meter.lvl-ok .meter-fill {
    background: var(--success);
  }

  .meter.lvl-low .meter-fill {
    background: var(--warning);
  }

  .meter.lvl-critical .meter-fill {
    background: var(--danger);
  }

  .meter.lvl-unknown .meter-fill {
    opacity: 0.35;
  }

  .pill.pool-chip {
    gap: 5px;
    font-family: var(--font-mono);
  }

  .pill.pool-chip.exhausted {
    color: var(--danger);
    border-color: var(--danger-border);
  }

  .pool-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--glass-card-bg);
    font-size: 11px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pool-name {
    font-weight: 600;
    color: var(--text-primary);
  }

  .pool-val {
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .pool-pill.exhausted {
    border-color: var(--danger-border);
    background: var(--danger-soft);
  }

  .pool-pill.exhausted .pool-val,
  .pool-pill.exhausted .pool-name {
    color: var(--danger);
  }

  .pools-note {
    flex: 1;
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .pools-note.err {
    color: var(--danger);
  }

  .icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .icon-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .spinning {
    animation: spin 0.9s linear infinite;
  }

  /* ---- Toolbar ---- */
  .toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }

  .filters {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-right: auto;
  }

  .filter-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-family: inherit;
    font-size: 11px;
    cursor: pointer;
  }

  .filter-chip:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .filter-chip.on {
    color: var(--text-primary);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .filter-chip.f-attention.on {
    color: var(--swarm-st-attention);
    border-color: var(--danger-border);
    background: var(--danger-soft);
  }

  .filter-n {
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .toolbar:focus {
    outline: none;
  }

  .toolbar:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
    border-radius: 6px;
  }

  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    cursor: pointer;
    user-select: none;
  }

  .toggle input {
    accent-color: var(--accent-color);
    margin: 0;
  }

  /* ---- Buttons ---- */
  .btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    border-radius: 7px;
    border: 1px solid transparent;
    font-family: inherit;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease, opacity 120ms ease;
  }

  .btn.small {
    height: 26px;
    padding: 0 9px;
    font-size: 11.5px;
  }

  .btn.primary {
    background: var(--accent-color);
    color: var(--text-on-accent);
  }

  .btn.primary:hover:not(:disabled):not([aria-disabled='true']) {
    background: var(--accent-hover);
  }

  .btn.ghost {
    background: transparent;
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .btn.ghost:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .btn.danger {
    background: var(--danger-fill);
    color: #fff;
  }

  .btn.danger:hover:not(:disabled) {
    background: var(--danger-fill-hover);
  }

  .btn.danger-text {
    color: var(--danger);
  }

  .btn.danger-text:hover:not(:disabled) {
    background: var(--danger-soft);
    color: var(--danger);
    border-color: var(--danger-border);
  }

  .btn:disabled,
  .btn[aria-disabled='true'] {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .link-btn {
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: 11.5px;
    cursor: pointer;
    padding: 0 4px;
  }

  .link-btn:hover {
    text-decoration: underline;
  }

  button:focus-visible,
  select:focus-visible,
  input[type='checkbox']:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  /* ---- Banners ---- */
  .banner {
    margin: 0;
    padding: 6px 9px;
    border-radius: 7px;
    font-size: 11.5px;
    line-height: 1.45;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
    overflow-wrap: anywhere;
  }

  .banner.error {
    background: var(--danger-soft);
    border: 1px solid var(--danger-border);
    color: var(--danger);
  }

  .banner.warn {
    align-items: center;
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    color: var(--warning);
  }

  /* ---- Add form ---- */
  .add-form {
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 11px;
    border-radius: 10px;
    border: 1px solid var(--accent-border);
    background: var(--glass-card-bg);
  }

  .form-row.two {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .field label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .field input,
  .field select,
  .field textarea,
  .switch-row select {
    width: 100%;
    min-width: 0;
    padding: 5px 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12px;
    outline: none;
  }

  .field input,
  .field select,
  .switch-row select {
    height: 28px;
  }

  .field textarea {
    resize: vertical;
    line-height: 1.45;
    min-height: 64px;
  }

  .field input:focus,
  .field select:focus,
  .field textarea:focus,
  .switch-row select:focus {
    border-color: var(--accent-border);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .field input[aria-invalid='true'] {
    border-color: var(--danger);
  }

  .hint {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .hint.err {
    color: var(--danger);
  }

  .form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  /* ---- Rows ---- */
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .row {
    border-radius: 8px;
    border: 1px solid transparent;
    transition: border-color 200ms ease, box-shadow 200ms ease, background-color 200ms ease;
    scroll-margin: 10px;
  }

  .row:hover,
  .row.open {
    background: var(--glass-card-bg);
    border-color: var(--border-subtle);
  }

  .row.coordinator .row-name {
    color: var(--accent-text);
  }

  .row.killed {
    opacity: 0.55;
  }

  .row.highlight {
    border-color: var(--accent-border);
    box-shadow: 0 0 0 2px var(--accent-border);
    animation: ring-pulse 1.6s ease 1;
  }

  @keyframes ring-pulse {
    0% {
      box-shadow: 0 0 0 6px var(--accent-soft);
    }
    100% {
      box-shadow: 0 0 0 2px var(--accent-border);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .row.highlight,
    .spinning {
      animation: none;
    }
  }

  .row-main {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-width: 0;
    padding: 6px 8px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--text-secondary);
    font-family: inherit;
    font-size: 11.5px;
    text-align: left;
    cursor: pointer;
  }

  .row-main :global(.chev) {
    flex-shrink: 0;
    color: var(--text-muted);
    transition: transform 120ms ease;
  }

  .row.open .row-main :global(.chev) {
    transform: rotate(90deg);
  }

  @media (prefers-reduced-motion: reduce) {
    .row-main :global(.chev) {
      transition: none;
    }
  }

  .row-name {
    flex-shrink: 0;
    max-width: 38%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .row-model {
    flex-shrink: 1;
    max-width: 28%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .row-activity {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
  }

  .row-activity.live {
    color: var(--text-secondary);
    background: linear-gradient(
      90deg,
      var(--text-secondary) 0%,
      var(--text-secondary) 40%,
      var(--text-primary) 50%,
      var(--text-secondary) 60%,
      var(--text-secondary) 100%
    );
    background-size: 250% 100%;
    background-clip: text;
    -webkit-background-clip: text;
    -webkit-text-fill-color: transparent;
    animation: member-activity-shimmer var(--dur-shimmer, 2s) linear infinite;
  }

  @keyframes member-activity-shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: 0% 0;
    }
  }

  .row-activity.attn {
    color: var(--swarm-st-attention);
    font-weight: 600;
  }

  @media (prefers-reduced-motion: reduce) {
    .row-activity.live {
      animation: none;
      background: none;
      color: var(--text-primary);
      -webkit-text-fill-color: currentColor;
    }
  }

  .row-ago {
    flex-shrink: 0;
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .row-panel {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 2px 10px 10px 26px;
  }

  .inspect {
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding-top: 7px;
    border-top: 1px solid var(--border-subtle);
  }

  .inspect-title {
    margin: 0;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .inspect-list {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 3px 10px;
    margin: 0;
    font-size: 11.5px;
  }

  .inspect-list dt {
    color: var(--text-muted);
  }

  .inspect-list dd {
    margin: 0;
    min-width: 0;
    color: var(--text-primary);
    overflow-wrap: anywhere;
  }

  .inspect-list dd.brief {
    white-space: pre-wrap;
    max-height: 160px;
    overflow-y: auto;
    line-height: 1.45;
  }

  .path-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--text-secondary);
  }

  .state-label {
    font-size: 10.5px;
    font-weight: 500;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .state-label.st-working {
    color: var(--swarm-st-working);
  }

  .state-label.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .state-label.st-stopped {
    color: var(--swarm-st-stopped);
  }

  .state-label.st-killed {
    color: var(--swarm-st-killed);
  }

  .state-label.st-attention {
    color: var(--swarm-st-attention);
    font-weight: 600;
  }

  /* Shape + shared token colour per state, so state never relies on colour alone. */
  .st-glyph {
    display: inline-block;
    width: 1em;
    flex-shrink: 0;
    text-align: center;
    font-size: 10px;
    line-height: 1;
    color: var(--swarm-st-stopped);
  }

  .row-main .st-glyph {
    font-size: 11px;
  }

  .st-glyph.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-glyph.st-killed {
    color: var(--swarm-st-killed);
  }

  .st-glyph.st-attention {
    color: var(--swarm-st-attention);
  }

  .behind.warn {
    color: var(--warning);
    font-weight: 600;
  }

  .badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .pill {
    display: inline-flex;
    align-items: center;
    max-width: 100%;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    font-size: 10.5px;
    line-height: 16px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-secondary);
    background: var(--sidebar-slot-bg);
  }

  .pill.fam-claude {
    color: #e8916f;
    background: rgba(217, 119, 87, 0.14);
    border-color: rgba(217, 119, 87, 0.32);
  }

  .pill.fam-gemini {
    color: #7aa7ff;
    background: rgba(66, 133, 244, 0.14);
    border-color: rgba(66, 133, 244, 0.32);
  }

  .pill.fam-grok {
    color: #c084fc;
    background: rgba(168, 85, 247, 0.14);
    border-color: rgba(168, 85, 247, 0.32);
  }

  :global(:root[data-theme='light']) .pill.fam-claude {
    color: #b4532f;
  }

  :global(:root[data-theme='light']) .pill.fam-gemini {
    color: #1d5fd1;
  }

  :global(:root[data-theme='light']) .pill.fam-grok {
    color: #7e22ce;
  }

  .pill.branch {
    font-family: var(--font-mono);
  }

  .act-kind {
    margin-right: 4px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .act-detail {
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .act-time {
    margin-left: 4px;
    color: var(--text-muted);
    font-size: 10.5px;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }

  .confirm {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    width: 100%;
    padding: 6px 8px;
    border-radius: 7px;
    background: var(--danger-soft);
    border: 1px solid var(--danger-border);
  }

  .confirm-text {
    flex: 1 1 100%;
    font-size: 11.5px;
    color: var(--danger);
  }

  .switch-row {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .switch-row select {
    flex: 1;
    width: auto;
  }

  .empty {
    padding: 22px 12px;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }
</style>
