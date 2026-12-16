<script lang="ts">
  import { Cloud, Laptop, Play, Sparkles, UserPlus, Users, X } from 'lucide-svelte';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { Badge, Button, EmptyState } from '../ui';
  import { draftDisplayName, draftDisplaySubtitle } from '../../botDrafts';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import type { TeamPersona } from '../../teamTypes';
  import {
    PERSONA_HEALTH_LABELS,
    personaHealth,
    personaRuntimeDescription,
    personaRuntimeLabel
  } from '../../teamDisplay';

  interface Props {
    /** DOM id of this tab panel; Tabs links its tab to it via aria-controls. */
    id: string;
    labelledBy: string;
  }

  let { id, labelledBy }: Props = $props();

  let listEl = $state<HTMLUListElement | null>(null);
  let focusedId = $state<string | null>(null);

  const teamView = $derived(store.workspaceView === 'team');
  const allSelected = $derived(
    teamView && !teamStore.builderVisible && teamStore.selectedPersona === 'all'
  );
  const builderActive = $derived(teamView && teamStore.builderVisible && !teamStore.activeDraftId);
  const isRemoteBrain = $derived(teamStore.brainConfig.mode === 'remote');
  const brainTone = $derived.by((): 'ok' | 'warn' | 'bad' => {
    const status = teamStore.connectionStatus;
    if (status === 'connected') return 'ok';
    if (status === 'connecting') return 'warn';
    if (status === 'error') return 'bad';
    return isRemoteBrain ? 'bad' : 'ok';
  });

  type BotFilter = 'all' | 'active' | 'running' | 'pending' | 'failed' | 'paused';
  const BOT_FILTERS: { id: BotFilter; label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'active', label: 'Active' },
    { id: 'running', label: 'Running' },
    { id: 'pending', label: 'Pending' },
    { id: 'failed', label: 'Failed' },
    { id: 'paused', label: 'Paused' }
  ];
  let botFilter = $state<BotFilter>('all');

  function matchesBotFilter(persona: TeamPersona, filter: BotFilter): boolean {
    switch (filter) {
      case 'all':
        return true;
      case 'active':
        return persona.enabled;
      case 'running':
        return teamStore.isPersonaRunning(persona.id);
      case 'pending':
        return teamStore.pendingCountByPersona(persona.id) > 0;
      case 'failed':
        return Boolean(persona.lastError);
      case 'paused':
        return !persona.enabled;
    }
  }

  const visibleBotFilters = $derived(
    BOT_FILTERS.filter(
      (f) =>
        f.id === 'all' ||
        f.id === botFilter ||
        teamStore.personas.some((p) => matchesBotFilter(p, f.id)) ||
        (f.id === 'running' && teamStore.hasActiveDraftWork)
    )
  );
  const visibleDrafts = $derived.by(() => {
    if (botFilter === 'all') return teamStore.sidebarDrafts;
    if (botFilter === 'running') {
      return teamStore.sidebarDrafts.filter((d) => d.thinking || d.creating);
    }
    return [];
  });
  const filteredPersonas = $derived(teamStore.personas.filter((p) => matchesBotFilter(p, botFilter)));

  const rowIds = $derived([
    'all',
    ...visibleDrafts.map((d) => `draft:${d.id}`),
    ...filteredPersonas.map((p) => p.id)
  ]);
  /** The one row that is reachable with Tab (roving tabindex). */
  const tabStopId = $derived.by(() => {
    if (focusedId && rowIds.includes(focusedId)) return focusedId;
    if (teamView && teamStore.activeDraftId) {
      const draftKey = `draft:${teamStore.activeDraftId}`;
      if (rowIds.includes(draftKey)) return draftKey;
    }
    const selected = teamView && !teamStore.builderVisible ? teamStore.selectedPersona : null;
    if (selected && rowIds.includes(selected)) return selected;
    return 'all';
  });

  function handleListKeydown(e: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const buttons = Array.from(listEl?.querySelectorAll<HTMLButtonElement>('.team-btn') ?? []);
    const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (idx === -1) return;
    e.preventDefault();
    let nextIdx = idx;
    if (e.key === 'ArrowDown') nextIdx = Math.min(idx + 1, buttons.length - 1);
    else if (e.key === 'ArrowUp') nextIdx = Math.max(idx - 1, 0);
    else if (e.key === 'Home') nextIdx = 0;
    else nextIdx = buttons.length - 1;
    buttons[nextIdx]?.focus();
  }

  function openBrainSettings() {
    store.settingsTab = 'brain';
    store.settingsOpen = true;
  }

  async function runTeamCheck() {
    if (teamStore.isAnyRunning) return;
    try {
      await teamStore.runAllPersonas();
    } catch (err) {
      store.showToast(err instanceof Error && err.message ? err.message : 'Bot check failed', {
        variant: 'error'
      });
    }
  }
</script>

<div {id} class="team-panel" role="tabpanel" aria-labelledby={labelledBy}>
  {#if teamStore.personas.length > 0}
    <div class="bot-pills" role="group" aria-label="Filter bots">
      {#each visibleBotFilters as filter (filter.id)}
        <button
          type="button"
          class="bot-pill"
          class:on={botFilter === filter.id}
          aria-pressed={botFilter === filter.id}
          onclick={() => (botFilter = filter.id)}
        >
          {filter.label}
        </button>
      {/each}
    </div>
  {/if}

  <nav class="team-scroll" aria-label="Bots">
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <ul class="team-list" role="list" bind:this={listEl} onkeydown={handleListKeydown}>
      <li class="team-item" class:active={allSelected}>
        <button
          type="button"
          class="team-btn"
          tabindex={tabStopId === 'all' ? 0 : -1}
          onfocus={() => (focusedId = 'all')}
          aria-current={allSelected ? 'page' : undefined}
          aria-label={`All Bots, ${teamStore.personas.length} ${teamStore.personas.length === 1 ? 'bot' : 'bots'}${teamStore.pendingCount > 0 ? `, ${teamStore.pendingCount} pending` : ''}`}
          onclick={() => store.openTeam('all')}
        >
          <span class="team-avatar all" aria-hidden="true">
            <Users size={13} />
          </span>
          <span class="team-text">
            <span class="team-name">All Bots</span>
            <span class="team-role">
              {teamStore.personas.length}
              {teamStore.personas.length === 1 ? 'bot' : 'bots'}
              {#if teamStore.sidebarDrafts.length > 0}
                · {teamStore.sidebarDrafts.length}
                {teamStore.sidebarDrafts.length === 1 ? 'draft' : 'drafts'}
              {/if}
            </span>
          </span>
          {#if teamStore.pendingCount > 0}
            <Badge tone="accent" size="xs" pill aria-hidden="true">{teamStore.pendingCount}</Badge>
          {/if}
        </button>
      </li>

      {#each visibleDrafts as draftSession (draftSession.id)}
        {@const rowKey = `draft:${draftSession.id}`}
        {@const selected = teamView && teamStore.activeDraftId === draftSession.id}
        {@const busy = draftSession.thinking || draftSession.creating}
        {@const name = draftDisplayName(draftSession)}
        {@const subtitle = draftDisplaySubtitle(draftSession)}
        {@const unread = !selected && draftSession.hasUnread}
        <li class="team-item draft-item" class:active={selected}>
          <button
            type="button"
            class="team-btn"
            tabindex={tabStopId === rowKey ? 0 : -1}
            onfocus={() => (focusedId = rowKey)}
            aria-current={selected ? 'page' : undefined}
            aria-label={`${name}, Draft, ${subtitle}${unread ? ', ready to review' : ''}`}
            onclick={() => store.openTeamDraft(draftSession.id)}
          >
            <span class="team-avatar" class:draft-avatar={!draftSession.currentDraft} aria-hidden="true">
              {#if draftSession.currentDraft}
                <RobotAvatar
                  avatar={draftSession.currentDraft.avatar}
                  name={draftSession.currentDraft.name}
                  initials={draftSession.currentDraft.initials ?? undefined}
                  accent={draftSession.currentDraft.accent ?? '#5e6ad2'}
                  size={26}
                  rounded="rounded"
                />
              {:else}
                <Sparkles size={13} />
              {/if}
              <span class="team-dot" data-health={busy ? 'running' : 'idle'}></span>
            </span>
            <span class="team-text">
              <span class="team-name-row">
                <span class="team-name">{name}</span>
                <span class="team-runtime" data-runtime="draft" aria-hidden="true">Draft</span>
              </span>
              <span class="team-role">{subtitle}</span>
            </span>
            {#if unread}
              <span class="draft-unread-dot" aria-hidden="true" title="Draft ready"></span>
            {/if}
          </button>
          <button
            type="button"
            class="draft-discard-btn"
            aria-label={`Discard draft ${name}`}
            title="Discard draft"
            onclick={() => teamStore.discardDraft(draftSession.id)}
          >
            <X size={12} aria-hidden="true" />
          </button>
        </li>
      {/each}

      {#each filteredPersonas as persona (persona.id)}
        {@const running = teamStore.isPersonaRunning(persona.id)}
        {@const health = personaHealth(persona, running)}
        {@const pending = teamStore.pendingCountByPersona(persona.id)}
        {@const selected = teamView && teamStore.selectedPersona === persona.id}
        {@const unreadCount = teamView ? 0 : teamStore.unreadCountByPersona(persona.id)}
        <li class="team-item" class:active={selected} class:off={!persona.enabled}>
          <button
            type="button"
            class="team-btn"
            tabindex={tabStopId === persona.id ? 0 : -1}
            onfocus={() => (focusedId = persona.id)}
            aria-current={selected ? 'page' : undefined}
            aria-label={`${persona.name}, ${persona.role}, ${personaRuntimeDescription(persona, store.agents)}, ${PERSONA_HEALTH_LABELS[health]}${pending > 0 ? `, ${pending} pending` : ''}${unreadCount > 0 ? `, ${unreadCount} unread` : ''}`}
            title={persona.lastError ? `Last run failed: ${persona.lastError}` : undefined}
            onclick={() => store.openTeam(persona.id)}
          >
            <span class="team-avatar" aria-hidden="true">
              <RobotAvatar
                avatar={persona.avatar}
                personaId={persona.id}
                name={persona.name}
                initials={persona.initials}
                accent={persona.accent}
                size={26}
                rounded="rounded"
              />
              <span class="team-dot" data-health={health}></span>
            </span>
            <span class="team-text">
              <span class="team-name-row">
                <span class="team-name">{persona.name}</span>
                <span class="team-runtime" data-runtime={persona.runtime} aria-hidden="true">
                  {personaRuntimeLabel(persona, store.agents)}
                </span>
              </span>
              <span class="team-role">{persona.role}</span>
            </span>
            {#if unreadCount > 0}
              <span class="unread-count" aria-hidden="true" title={`${unreadCount} unread`}>{unreadCount}</span>
            {/if}
            {#if pending > 0}
              <Badge tone="accent" size="xs" pill aria-hidden="true">{pending}</Badge>
            {/if}
          </button>
        </li>
      {/each}
    </ul>

    {#if teamStore.personas.length === 0 && teamStore.sidebarDrafts.length === 0}
      <EmptyState
        compact
        title={teamStore.isLoading
          ? 'Loading bots…'
          : teamStore.connectionStatus === 'error'
            ? 'Bot brain unreachable'
            : 'No bots yet'}
        description={!teamStore.isLoading && teamStore.connectionStatus !== 'error'
          ? 'Chat to create one.'
          : undefined}
      />
    {/if}
  </nav>

  <div class="team-actions">
    <div class="team-action-row">
      <Button
        class="team-action-btn"
        active={builderActive}
        aria-current={builderActive ? 'page' : undefined}
        title="Create a new bot in chat"
        onclick={() => store.openTeamBuilder()}
      >
        <UserPlus size={14} aria-hidden="true" />
        <span>New bot</span>
      </Button>
      <Button
        class="team-action-btn"
        loading={teamStore.isAnyRunning}
        disabled={teamStore.personas.length === 0}
        title="Run a check for all active bots"
        onclick={() => void runTeamCheck()}
      >
        {#if teamStore.isAnyRunning}
          <span>Checking…</span>
        {:else}
          <Play size={12} aria-hidden="true" />
          <span>Run Check</span>
        {/if}
      </Button>
    </div>
    <button
      type="button"
      class="brain-pill"
      data-tone={brainTone}
      onclick={openBrainSettings}
      aria-label={`Bot brain: ${isRemoteBrain ? 'Cloud Brain' : 'Local'}, ${teamStore.connectionStatus}. Open brain settings`}
      title={isRemoteBrain && teamStore.brainConfig.remoteUrl
        ? teamStore.brainConfig.remoteUrl
        : 'Bots run locally'}
    >
      <span class="brain-dot" aria-hidden="true"></span>
      {#if isRemoteBrain}
        <Cloud size={12} aria-hidden="true" />
      {:else}
        <Laptop size={12} aria-hidden="true" />
      {/if}
      <span>{isRemoteBrain ? 'Cloud Brain' : 'Local'}</span>
      <span class="brain-status">{teamStore.connectionStatus}</span>
    </button>
  </div>
</div>

<style>
  .team-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .bot-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-track);
  }

  .bot-pill {
    height: 22px;
    padding: 0 8px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      box-shadow var(--dur-fast) var(--ease-out);
  }

  .bot-pill:hover {
    color: var(--text-primary);
  }

  .bot-pill.on {
    background: var(--bg-track-active);
    color: var(--text-strong);
    box-shadow: var(--shadow-track-active);
  }

  .team-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-right: 2px;
  }

  .team-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .team-item {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-md, 8px);
  }

  .team-item:hover,
  .team-item:focus-within {
    background: var(--sidebar-row-hover);
  }

  .team-item.active {
    background: var(--bg-selected);
  }

  .team-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 8px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .team-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .team-avatar {
    position: relative;
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    border-radius: 7px;
    color: #ffffff;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .team-avatar.all {
    background: var(--accent-soft);
    color: var(--accent-text);
    box-sizing: border-box;
  }

  .team-avatar.draft-avatar {
    background: var(--accent-soft);
    color: var(--accent-text);
    box-sizing: border-box;
  }

  .team-item.off .team-avatar {
    opacity: 0.5;
  }

  .team-dot {
    --health: var(--success);
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--health);
    border: 2px solid var(--bg-sidebar);
  }

  .team-item.active .team-dot {
    border-color: var(--bg-selected);
  }

  .team-dot[data-health='idle'] {
    --health: var(--warning);
  }

  .team-dot[data-health='off'] {
    --health: var(--text-muted);
  }

  .team-dot[data-health='error'] {
    --health: var(--danger);
  }

  .team-dot[data-health='running'] {
    --health: var(--accent-color);
    animation: team-pulse 1.2s ease-in-out infinite;
  }

  @keyframes team-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .team-dot[data-health='running'] {
      animation: none;
    }
  }

  .team-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .team-name-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .team-name {
    min-width: 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .team-role {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .team-runtime {
    flex-shrink: 0;
    max-width: 80px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 9.5px;
    font-weight: 600;
    line-height: 15px;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    background: var(--bg-surface);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .team-runtime[data-runtime='acp'] {
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .team-runtime[data-runtime='cursor'],
  .team-runtime[data-runtime='draft'] {
    color: var(--warning);
    background: var(--warning-soft);
  }

  .draft-unread-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--unread-dot);
  }

  .draft-discard-btn {
    position: absolute;
    right: 6px;
    top: 50%;
    transform: translateY(-50%);
    width: 22px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: 6px;
    background: var(--bg-surface);
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    opacity: 0;
    pointer-events: none;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .draft-item:hover .draft-discard-btn,
  .draft-item:focus-within .draft-discard-btn {
    opacity: 1;
    pointer-events: auto;
  }

  .draft-discard-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .draft-discard-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .unread-count {
    flex: none;
    min-width: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--unread-dot);
    color: var(--text-on-accent);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 16px;
    text-align: center;
    font-variant-numeric: tabular-nums;
    box-sizing: border-box;
  }

  .team-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 2px;
  }

  .team-action-row {
    display: flex;
    gap: 6px;
  }

  .team-action-row :global(.team-action-btn) {
    flex: 1;
    min-width: 0;
    padding: 0 10px;
    overflow: hidden;
  }

  .brain-pill {
    --tone: var(--success);
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px 0 8px;
    border-radius: 999px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .brain-pill[data-tone='warn'] {
    --tone: var(--warning);
  }

  .brain-pill[data-tone='bad'] {
    --tone: var(--danger);
  }

  .brain-pill:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .brain-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .brain-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tone);
  }

  .brain-status {
    color: var(--text-muted);
  }
</style>
