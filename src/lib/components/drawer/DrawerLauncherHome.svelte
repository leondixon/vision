<script lang="ts">
  import { onMount } from 'svelte';
  import {
    ArrowRightLeft,
    ChevronRight,
    FileText,
    GitBranch,
    Globe,
    Hash,
    Layers,
    MessagesSquare,
    Network,
    Terminal,
    Ticket,
    Users
  } from 'lucide-svelte';
  import { formatSwarmStatusLabel } from '../../clankCard';
  import { store } from '../../stores/app.svelte';
  import { swarmStore } from '../../stores/swarm.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { workStore } from '../../stores/work.svelte';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import { Badge } from '../ui';
  import type { ContextDrawerTab } from '../../uiState';

  type DrawerPanelTab = Exclude<ContextDrawerTab, 'home'>;

  interface Props {
    sideChatCount: number;
    terminalRunningCount: number;
    docFileCount: number;
    diffFileCount: number;
    onSelectTab: (tab: DrawerPanelTab) => void;
  }

  let { sideChatCount, terminalRunningCount, docFileCount, diffFileCount, onSelectTab }: Props =
    $props();

  interface LauncherEntry {
    tab: DrawerPanelTab;
    label: string;
    icon: typeof Ticket;
    count?: number;
  }

  // Order matters: Hand off sits between Slack and Changes in the two-column grid.
  const leadingEntries = $derived<LauncherEntry[]>([
    { tab: 'sidechat', label: 'Side Chat', icon: MessagesSquare, count: sideChatCount },
    { tab: 'terminal', label: 'Terminal', icon: Terminal, count: terminalRunningCount },
    { tab: 'docs', label: 'Docs', icon: FileText, count: docFileCount },
    { tab: 'browser', label: 'Browser', icon: Globe },
    { tab: 'work', label: 'Work Board', icon: Layers, count: workStore.activeCount },
    { tab: 'linear', label: 'Linear', icon: Ticket },
    { tab: 'slack', label: 'Slack', icon: Hash }
  ]);
  const changesEntry = $derived<LauncherEntry>({
    tab: 'diff',
    label: 'Changes',
    icon: GitBranch,
    count: diffFileCount
  });

  // Strictly the swarm linked to the active chat.
  const homeSwarm = $derived(swarmStore.linkedSwarmForChat(store.activeChatId));
  const homeSwarmLive = $derived(homeSwarm?.status === 'live');

  onMount(() => {
    if (!workStore.loaded && !workStore.loading) {
      void workStore.refresh();
    }
  });

  function openHandoff() {
    if (!store.activeChat) return;
    store.handoffModalOpen = true;
  }
</script>

{#snippet launcherItem(entry: LauncherEntry)}
  <button type="button" class="launcher-item" onclick={() => onSelectTab(entry.tab)}>
    <span class="launcher-icon" aria-hidden="true"><entry.icon size={16} /></span>
    <span class="launcher-label">
      {entry.label}
      {#if entry.count}
        <Badge size="xs" pill>{entry.count}</Badge>
      {/if}
    </span>
  </button>
{/snippet}

<div class="launcher-shell">
  <div class="launcher-inner">
    <h2 class="launcher-heading">Open something</h2>

    <div class="launcher-grid" role="group" aria-label="Available panels and tools">
      {#each leadingEntries as entry (entry.tab)}
        {@render launcherItem(entry)}
      {/each}

      <button
        type="button"
        class="launcher-item"
        onclick={openHandoff}
        disabled={!store.activeChat}
        title={store.activeChat ? 'Hand off current thread to another agent' : 'Open a chat to hand off'}
      >
        <span class="launcher-icon" aria-hidden="true"><ArrowRightLeft size={16} /></span>
        <span class="launcher-label">Hand off</span>
      </button>

      {@render launcherItem(changesEntry)}
    </div>

    <button
      type="button"
      class="launcher-card"
      onclick={() => store.openTeam('all')}
      aria-label={teamStore.pendingCount > 0
        ? `Open Bots workspace (${teamStore.pendingCount} pending ${teamStore.pendingCount === 1 ? 'suggestion' : 'suggestions'})`
        : 'Open Bots workspace'}
    >
      <span class="launcher-icon" aria-hidden="true"><Users size={16} /></span>
      <span class="card-text">
        <span class="card-title">
          Bots
          {#if teamStore.pendingCount > 0}
            <Badge size="xs" pill tone="success" dot pulse>{teamStore.pendingCount} new</Badge>
          {/if}
        </span>
        <span class="card-sub">AI bots suggesting work & one-click chats</span>
      </span>
      <ChevronRight size={14} class="card-chev" aria-hidden="true" />
    </button>

    <button
      type="button"
      class="launcher-card"
      class:live={homeSwarmLive}
      onclick={() => onSelectTab('swarm')}
      aria-label={homeSwarm
        ? `Open Clank: ${homeSwarm.title || homeSwarm.id}, ${formatSwarmStatusLabel(String(homeSwarm.status))}, ${homeSwarm.active_members} active`
        : 'Open Clank. Launch a multi-agent clank with /clank'}
    >
      <span class="launcher-icon" aria-hidden="true"><Network size={16} /></span>
      <span class="card-text">
        <span class="card-title">
          Clank
          {#if homeSwarm}
            <Badge size="xs" pill tone={homeSwarmLive ? 'success' : 'neutral'}>
              {#if homeSwarmLive}<ChatStatusIcon status="running" size={10} seed={homeSwarm.id} decorative />{/if}
              {formatSwarmStatusLabel(String(homeSwarm.status))}
            </Badge>
          {/if}
        </span>
        <span class="card-sub">
          {#if homeSwarm}
            {homeSwarm.title || homeSwarm.id}{homeSwarm.active_members > 0
              ? ` · ${homeSwarm.active_members} active`
              : ''}
          {:else}
            Launch a multi-agent clank with <code>/clank</code>
          {/if}
        </span>
      </span>
      <ChevronRight size={14} class="card-chev" aria-hidden="true" />
    </button>

    <p class="launcher-caption">Open a Linear issue, Slack thread, git diff, or clank to see it here.</p>
  </div>
</div>

<style>
  .launcher-shell {
    width: 100%;
    max-width: 300px;
  }

  .launcher-inner {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .launcher-heading {
    margin: 0;
    font-size: 13px;
    font-weight: 450;
    color: var(--text-secondary);
    letter-spacing: -0.01em;
  }

  .launcher-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px 20px;
  }

  .launcher-item {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 6px 8px;
    margin: -6px -8px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    transition: background-color 120ms ease, opacity 120ms ease;
  }

  .launcher-item:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .launcher-item:disabled {
    opacity: 0.42;
    cursor: not-allowed;
  }

  .launcher-item:focus-visible,
  .launcher-card:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  /* One neutral tile for every launcher entry; colour is reserved for real status (counts, live, errors). */
  .launcher-icon {
    width: 34px;
    height: 34px;
    border-radius: 9px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    background: var(--bg-surface);
    color: var(--text-secondary);
    transition: background-color 120ms ease, color 120ms ease;
  }

  .launcher-item:hover:not(:disabled) .launcher-icon,
  .launcher-item:focus-visible .launcher-icon,
  .launcher-card:hover .launcher-icon,
  .launcher-card:focus-visible .launcher-icon {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .launcher-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 14px;
    font-weight: 450;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .launcher-card {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    padding: 10px;
    border-radius: 11px;
    border: none;
    background: var(--bg-elevated);
    color: var(--text-primary);
    cursor: pointer;
    text-align: left;
    transition: background-color 120ms ease;
  }

  .launcher-card:hover {
    background: var(--bg-surface-hover);
  }

  .launcher-card :global(.card-chev) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .card-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .card-title {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 14px;
    font-weight: 450;
    color: var(--text-primary);
  }

  .card-sub {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .card-sub code {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 0 4px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .launcher-caption {
    margin: 8px 0 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
  }
</style>
