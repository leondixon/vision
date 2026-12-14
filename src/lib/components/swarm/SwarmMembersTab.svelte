<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { swarmStore } from '../../stores/swarm.svelte';
  import type {
    SwarmMember,
    SwarmMemberState,
    SwarmModelFamily,
    SwarmModelInfo,
    SwarmWorkspaceMode
  } from '../../swarmTypes';

  interface Props {
    highlightedMember?: string | null;
    onJumpToBoard?: (member: string) => void;
  }
  let { highlightedMember = null, onJumpToBoard }: Props = $props();

  // ---------------------------------------------------------------------------
  // Derived data
  // ---------------------------------------------------------------------------

  const snapshot = $derived(swarmStore.snapshot);
  const allMembers = $derived(snapshot?.members ?? []);
  const catalog = $derived(swarmStore.modelsCatalog);
  const models = $derived(catalog?.models ?? []);
  const pools = $derived(catalog?.pools ?? []);
  const swarmStatus = $derived(snapshot?.meta.status ?? swarmStore.activeSwarmMeta?.status ?? 'live');
  const isStopped = $derived(swarmStatus === 'stopped');

  let includeKilled = $state(false);

  const workers = $derived(allMembers.filter((m) => m.name !== 'coordinator'));
  const coordinatorMember = $derived(allMembers.find((m) => m.name === 'coordinator') ?? null);
  const visibleWorkers = $derived(includeKilled ? workers : workers.filter((m) => m.state !== 'killed'));
  const workingCount = $derived(workers.filter((m) => m.state === 'working').length);
  const waitingCount = $derived(workers.filter((m) => m.state === 'waiting').length);
  const stoppedCount = $derived(workers.filter((m) => m.state === 'stopped').length);
  const killedCount = $derived(workers.filter((m) => m.state === 'killed').length);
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

  onMount(() => {
    if (!swarmStore.modelsCatalog && !swarmStore.loadingModels) void swarmStore.refreshModels(true);
  });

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
      flashName = name;
    });
    void tick().then(() => {
      const el = document.getElementById(`swarm-member-${name}`);
      if (!el) return;
      const reduce = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
      el.scrollIntoView({ behavior: reduce ? 'auto' : 'smooth', block: 'nearest' });
      el.focus({ preventScroll: true });
    });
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

  const NAME_RE = /^[a-z0-9][a-z0-9_-]{0,23}$/;
  const trimmedAddName = $derived(addName.trim());
  const addNameInvalid = $derived(trimmedAddName.length > 0 && !NAME_RE.test(trimmedAddName));
  const addNameTaken = $derived(allMembers.some((m) => m.name === trimmedAddName) || trimmedAddName === 'coordinator');
  const canSubmitAdd = $derived(
    !adding && !isStopped && NAME_RE.test(trimmedAddName) && !addNameTaken && addBrief.trim().length > 0
  );

  async function toggleAdd() {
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
        resetAdd();
        addOpen = false;
      } else {
        addError = swarmStore.actionError ?? 'Failed to add clanker';
      }
    } finally {
      adding = false;
    }
  }

  // ---------------------------------------------------------------------------
  // Per-member actions
  // ---------------------------------------------------------------------------

  let switchOpenFor = $state<string | null>(null);
  let switchChoice = $state('');
  let confirmKillFor = $state<string | null>(null);
  let pending = $state<Record<string, boolean>>({});

  function canSwitch(m: SwarmMember): boolean {
    return (m.state === 'waiting' || m.state === 'stopped') && models.length > 0;
  }

  function openSwitch(m: SwarmMember) {
    confirmKillFor = null;
    if (switchOpenFor === m.name) {
      switchOpenFor = null;
      return;
    }
    const current = models.find((x) => x.id === m.model && x.backend === m.backend);
    const firstOther = models.find((x) => x.available && modelKey(x) !== (current ? modelKey(current) : ''));
    switchChoice = firstOther ? modelKey(firstOther) : '';
    switchOpenFor = m.name;
  }

  async function applySwitch(m: SwarmMember) {
    const info = modelByKey(switchChoice);
    if (!info) return;
    pending = { ...pending, [m.name]: true };
    try {
      await swarmStore.changeMemberModel(
        m.name,
        info.id,
        info.backend,
        info.effort ?? undefined,
        'Switched from Clankers UI'
      );
      if (!swarmStore.actionError) switchOpenFor = null;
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

  function onKillEscape(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      confirmKillFor = null;
    }
  }

  function onAddEscape(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      addOpen = false;
    }
  }

  async function confirmKill(m: SwarmMember) {
    pending = { ...pending, [m.name]: true };
    try {
      await swarmStore.killMember(m.name);
      confirmKillFor = null;
    } finally {
      pending = { ...pending, [m.name]: false };
    }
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

  const STATE_LABEL: Record<SwarmMemberState, string> = {
    working: 'Working',
    waiting: 'Waiting',
    stopped: 'Stopped',
    killed: 'Killed'
  };

  const FAMILY_LABEL: Record<SwarmModelFamily, string> = {
    claude: 'Claude',
    gemini: 'Gemini',
    grok: 'Grok',
    other: 'Other'
  };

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

{#snippet statusDot(state: SwarmMemberState | 'live')}
  <span class={`status-dot st-${state}`} aria-hidden="true"></span>
{/snippet}

<div class="members-tab">
  <!-- Quota pools strip -->
  <section class="pools" aria-label="Quota pools">
    {#if pools.length > 0}
      <ul class="pool-list">
        {#each pools as p (p.pool)}
          <li class="pool-pill" class:exhausted={p.exhausted} title={poolTitle(p)}>
            <span class="pool-name">{p.pool}</span>
            <span class="pool-val">{p.exhausted ? 'exhausted' : poolSummary(p)}</span>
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
  <div class="toolbar">
    <p class="counts" aria-live="polite">
      <span><strong>{workingCount}</strong> working</span>
      <span aria-hidden="true">·</span>
      <span><strong>{waitingCount}</strong> waiting</span>
      {#if stoppedCount > 0}
        <span aria-hidden="true">·</span>
        <span><strong>{stoppedCount}</strong> stopped</span>
      {/if}
    </p>
    <label class="toggle">
      <input type="checkbox" bind:checked={includeKilled} />
      Show killed{killedCount > 0 ? ` (${killedCount})` : ''}
    </label>
    {#if !isStopped}
      <button
        type="button"
        class="btn primary small"
        aria-expanded={addOpen}
        aria-controls="swarm-add-worker-form"
        onclick={toggleAdd}
      >
        {addOpen ? 'Close' : '+ Add Clanker'}
      </button>
    {/if}
  </div>

  {#if swarmStore.actionError && !addOpen}
    <p class="banner error" role="alert">
      <span>{swarmStore.actionError}</span>
      <button type="button" class="link-btn" onclick={() => (swarmStore.actionError = null)}>Dismiss</button>
    </p>
  {/if}

  <!-- Add worker form -->
  {#if addOpen && !isStopped}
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
            bind:value={addName} onkeydown={onAddEscape}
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
          <input id="swarm-add-role" bind:value={addRole} onkeydown={onAddEscape} placeholder="Frontend author" autocomplete="off" />
        </div>
      </div>
      <div class="form-row two">
        <div class="field">
          <label for="swarm-add-model">Model</label>
          <select id="swarm-add-model" bind:value={addModelKey} onkeydown={onAddEscape}>
            <option value="">Default model</option>
            {#each models as m (modelKey(m))}
              <option value={modelKey(m)}>{modelOptionLabel(m)}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <label for="swarm-add-workspace">Workspace</label>
          <select id="swarm-add-workspace" bind:value={addWorkspace} onkeydown={onAddEscape}>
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
          bind:value={addBrief} onkeydown={onAddEscape}
          rows="4"
          required
          placeholder="What this clanker owns and what done looks like…"
        ></textarea>
      </div>
      {#if addError}
        <p class="banner error" role="alert">{addError}</p>
      {/if}
      <div class="form-actions">
        <button
          type="button"
          class="btn ghost small"
          onclick={() => {
            resetAdd();
            addOpen = false;
          }}>Cancel</button
        >
        <button type="submit" class="btn primary small" disabled={!canSubmitAdd}>
          {adding ? 'Adding…' : 'Add clanker'}
        </button>
      </div>
    </form>
  {/if}

  <!-- Member cards -->
  <ul class="cards" aria-label="Clank members">
    <!-- Coordinator -->
    <li>
      <article
        id="swarm-member-coordinator"
        class="card coordinator"
        class:highlight={flashName === 'coordinator'}
        aria-label="Coordinator"
        tabindex="-1"
      >
        <header class="card-hdr">
          {@render statusDot(coordinatorMember?.state ?? (isStopped ? 'stopped' : 'live'))}
          <div class="card-title">
            <span class="name">@coordinator</span>
            <span class="role">{coordinatorMember?.role || 'You · orchestrates the swarm'}</span>
          </div>
          <span class="sr-only">Status: {isStopped ? 'stopped' : 'live'}</span>
          <span class="pill fam-other">human</span>
        </header>
        <div class="stats">
          <span>{coordinatorPosts} posts</span>
          <span aria-hidden="true">·</span>
          <span>{workers.length - killedCount} active clankers</span>
        </div>
        {#if onJumpToBoard}
          <div class="actions">
            <button type="button" class="btn ghost small" onclick={() => onJumpToBoard?.('coordinator')}>
              Board
            </button>
          </div>
        {/if}
      </article>
    </li>

    {#each visibleWorkers as m (m.name)}
      <li>
        <article
          id={`swarm-member-${m.name}`}
          class="card"
          class:highlight={flashName === m.name}
          class:killed={m.state === 'killed'}
          aria-label={`@${m.name}, ${STATE_LABEL[m.state]}`}
          tabindex="-1"
        >
          <header class="card-hdr">
            {@render statusDot(m.state)}
            <div class="card-title">
              <span class="name">@{m.name}</span>
              {#if m.role}<span class="role" title={m.role}>{m.role}</span>{/if}
            </div>
            <span class="sr-only">Status: {STATE_LABEL[m.state]}</span>
            <span class="state-label st-{m.state}">{STATE_LABEL[m.state]}</span>
          </header>

          <div class="badges">
            <span class={`pill fam-${m.family}`} title={`${FAMILY_LABEL[m.family]} · ${m.backend} · ${m.model}`}>
              {m.backend} · {modelLabel(m)}
            </span>
            <span class="pill ws" title={m.workspace_path}>{m.workspace_mode}</span>
            {#if m.git_branch}
              <span class="pill branch" title={m.git_branch}>{m.git_branch}</span>
            {/if}
          </div>

          {#if m.activity && m.state === 'working'}
            <div class="activity">
              <span class="spinner" aria-hidden="true"></span>
              <span class="act-kind">{m.activity.kind}</span>
              <span class="act-detail" title={m.activity.detail}>{m.activity.detail}</span>
            </div>
          {:else if m.activity && m.state !== 'killed'}
            <div class="activity idle">
              <span class="act-kind">{m.activity.kind}</span>
              <span class="act-detail" title={m.activity.detail}>{m.activity.detail}</span>
            </div>
          {/if}

          {#if m.quota_exhausted}
            <p class="banner warn">Quota exhausted — switch model to continue.</p>
          {/if}
          {#if m.last_error}
            <p class="banner error" title={m.last_error}>{m.last_error}</p>
          {/if}

          {#if m.usage && m.usage.turns > 0}
            <div class="stats" aria-label="Usage">
              <span>{m.usage.turns} turn{m.usage.turns === 1 ? '' : 's'}</span>
              <span aria-hidden="true">·</span>
              <span title="Input tokens">↑ {fmtTokens(m.usage.input_tokens)}</span>
              <span title="Output tokens">↓ {fmtTokens(m.usage.output_tokens)}</span>
              {#if m.usage.cost_usd > 0}
                <span aria-hidden="true">·</span>
                <span title="Cost">{fmtCost(m.usage.cost_usd)}</span>
              {/if}
            </div>
          {/if}

          {#if m.state !== 'killed'}
            <div class="actions">
              {#if confirmKillFor === m.name}
                <div
                  class="confirm"
                  role="group"
                  aria-label={`Confirm killing @${m.name}`}
                >
                  <span class="confirm-text">Kill @{m.name} and delete its workspace?</span>
                  <button
                    type="button"
                    class="btn danger small"
                    disabled={pending[m.name]}
                    onkeydown={onKillEscape}
                    onclick={() => confirmKill(m)}
                  >{pending[m.name] ? 'Killing…' : 'Confirm Kill'}</button>
                  <button
                    type="button"
                    class="btn ghost small"
                    data-kill-cancel={m.name}
                    onkeydown={onKillEscape}
                    onclick={() => (confirmKillFor = null)}>Cancel</button
                  >
                </div>
              {:else}
                <button
                  type="button"
                  class="btn ghost small"
                  aria-expanded={switchOpenFor === m.name}
                  aria-controls={`swarm-switch-${m.name}`}
                  disabled={!canSwitch(m) || pending[m.name]}
                  title={canSwitch(m) ? 'Switch model' : 'Only waiting or stopped clankers can switch model'}
                  onclick={() => openSwitch(m)}
                >Switch Model</button>
                {#if onJumpToBoard}
                  <button type="button" class="btn ghost small" onclick={() => onJumpToBoard?.(m.name)}>Board</button>
                {/if}
                <button
                  type="button"
                  class="btn ghost small danger-text"
                  aria-label={`Kill @${m.name}`}
                  disabled={pending[m.name]}
                  onclick={() => askKill(m)}
                >Kill</button>
              {/if}
            </div>

            {#if switchOpenFor === m.name && canSwitch(m)}
              <div id={`swarm-switch-${m.name}`} class="switch-row">
                <label class="sr-only" for={`swarm-switch-select-${m.name}`}>New model for @{m.name}</label>
                <select
                  id={`swarm-switch-select-${m.name}`}
                  bind:value={switchChoice}
                  onkeydown={(e) => {
                    if (e.key === 'Escape') {
                      e.preventDefault();
                      switchOpenFor = null;
                    }
                  }}
                >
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
          {/if}
        </article>
      </li>
    {:else}
      <li class="empty">
        {#if !snapshot}
          {swarmStore.loadingSnapshot ? 'Loading members…' : 'No clank selected'}
        {:else if workers.length > 0}
          All clankers are killed. Toggle “Show killed” to see them.
        {:else}
          No clankers yet.{isStopped ? '' : ' Use “+ Add Clanker” to bring one in.'}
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
    gap: 5px;
    flex: 1;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .pool-list::-webkit-scrollbar {
    display: none;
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
    border-color: rgba(229, 72, 77, 0.45);
    background: rgba(229, 72, 77, 0.12);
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

  .counts {
    margin: 0;
    display: inline-flex;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    margin-right: auto;
  }

  .counts strong {
    color: var(--text-primary);
    font-weight: 600;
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
    color: #fff;
  }

  .btn.primary:hover:not(:disabled) {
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
    background: var(--danger);
    color: #fff;
  }

  .btn.danger:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .btn.danger-text {
    color: var(--danger);
  }

  .btn.danger-text:hover:not(:disabled) {
    background: rgba(229, 72, 77, 0.12);
    color: var(--danger);
    border-color: rgba(229, 72, 77, 0.35);
  }

  .btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .link-btn {
    border: none;
    background: transparent;
    color: var(--accent-color);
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
    outline: 2px solid var(--accent-color);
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
    background: rgba(229, 72, 77, 0.12);
    border: 1px solid rgba(229, 72, 77, 0.3);
    color: var(--danger);
  }

  .banner.warn {
    background: rgba(245, 158, 11, 0.12);
    border: 1px solid rgba(245, 158, 11, 0.32);
    color: #fbbf24;
  }

  :global(:root[data-theme='light']) .banner.warn {
    color: #b45309;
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
    border-color: rgba(229, 72, 77, 0.55);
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

  /* ---- Cards ---- */
  .cards {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 10px 11px;
    border-radius: 10px;
    border: 1px solid var(--border-subtle);
    background: var(--glass-card-bg);
    transition: border-color 200ms ease, box-shadow 200ms ease, background-color 200ms ease;
    outline: none;
    scroll-margin: 10px;
  }

  .card:hover {
    background: var(--glass-card-hover);
  }

  .card.coordinator {
    border-color: var(--accent-border);
    background: color-mix(in srgb, var(--accent-soft) 45%, transparent);
  }

  .card.killed {
    opacity: 0.55;
  }

  .card.highlight {
    border-color: var(--accent-color);
    box-shadow: 0 0 0 2px var(--accent-border);
    animation: ring-pulse 1.6s ease 1;
  }

  .card:focus-visible {
    border-color: var(--accent-color);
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
    .card.highlight,
    .status-dot.st-working::after,
    .spinner,
    .spinning {
      animation: none;
    }
  }

  .card-hdr {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .card-title {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .role {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .state-label {
    font-size: 10.5px;
    font-weight: 500;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .state-label.st-working {
    color: #34d399;
  }

  .state-label.st-stopped {
    color: #fbbf24;
  }

  :global(:root[data-theme='light']) .state-label.st-working {
    color: #047857;
  }

  :global(:root[data-theme='light']) .state-label.st-stopped {
    color: #b45309;
  }

  .status-dot {
    position: relative;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--text-muted);
  }

  .status-dot.st-working,
  .status-dot.st-live {
    background: #10b981;
  }

  .status-dot.st-working::after {
    content: '';
    position: absolute;
    inset: -3px;
    border-radius: 50%;
    border: 2px solid #10b981;
    opacity: 0;
    animation: dot-pulse 1.4s ease-out infinite;
  }

  .status-dot.st-waiting {
    background: #60a5fa;
  }

  .status-dot.st-stopped {
    background: #f59e0b;
  }

  .status-dot.st-killed {
    background: transparent;
    border: 1.5px solid var(--text-muted);
  }

  @keyframes dot-pulse {
    0% {
      transform: scale(0.6);
      opacity: 0.8;
    }
    100% {
      transform: scale(1.5);
      opacity: 0;
    }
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

  .pill.ws,
  .pill.branch {
    font-family: var(--font-mono);
  }

  .activity {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 5px 8px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-size: 11.5px;
  }

  .activity.idle {
    opacity: 0.7;
  }

  .act-kind {
    font-weight: 600;
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .act-detail {
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .spinner {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid var(--border-medium);
    border-top-color: var(--accent-color);
    animation: spin 0.8s linear infinite;
    flex-shrink: 0;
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
    background: rgba(229, 72, 77, 0.08);
    border: 1px solid rgba(229, 72, 77, 0.3);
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
