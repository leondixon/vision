<script lang="ts">
  import { AlertTriangle, Bot, Download, Inbox, Loader2, PanelLeftOpen, Plus, RefreshCw, Search, Settings } from 'lucide-svelte';
  import BrandLogo from '../BrandLogo.svelte';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import { IconButton } from '../ui';
  import type { AgentUpdateDisplay } from '../../agentUpdates';
  import { store } from '../../stores/app.svelte';
  import { swarmStore } from '../../stores/swarm.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import type { ChatSessionStatus } from '../../chatStatus';
  import { deriveAppUpdateDisplay } from '../../appUpdate';
  import type { Chat } from '../../types';

  interface Props {
    collapsed: boolean;
    pinnedChats: Chat[];
    inboxCount: number;
    inboxTabLabel: string;
    teamView: boolean;
    teamUnread: boolean;
    teamTabLabel: string;
    providerLabel: string;
    agentUpdate: AgentUpdateDisplay | null;
    isMac: boolean;
    getChatStatus: (chatId: string) => ChatSessionStatus;
    onToggleCollapsed: () => void;
    onOpenInbox: () => void;
  }

  let {
    collapsed,
    pinnedChats,
    inboxCount,
    inboxTabLabel,
    teamView,
    teamUnread,
    teamTabLabel,
    providerLabel,
    agentUpdate,
    isMac,
    getChatStatus,
    onToggleCollapsed,
    onOpenInbox
  }: Props = $props();

  const mod = $derived(isMac ? '⌘' : 'Ctrl+');

  const appUpdate = $derived(deriveAppUpdateDisplay(store.appUpdate));

  const devBackendUpdate = $derived.by(() => {
    const s = store.devBackendStatus;
    if (!s?.enabled || s.state === 'clean') return null;
    const busy = s.state === 'building' || s.state === 'reloading';
    const isError = s.state === 'error';
    const files = s.changedFiles.length > 0 ? s.changedFiles.join(', ') : 'backend source';
    const label =
      s.state === 'building'
        ? 'Building backend…'
        : s.state === 'reloading'
          ? 'Reloading backend…'
          : isError
            ? 'Backend build failed'
            : 'Backend update';
    const tooltip = isError
      ? `${s.error || 'Build failed'} — Click to retry`
      : busy
        ? `${label} (active chats will resume automatically)`
        : `Backend update (${files}) — Click to rebuild & reload`;
    return { busy, isError, tooltip, ariaLabel: `${label}. ${tooltip}` };
  });

  let railTip = $state<{ text: string; x: number; y: number } | null>(null);

  function showRailTip(e: Event) {
    const target = (e.target as HTMLElement | null)?.closest<HTMLElement>('[data-tip]');
    if (!target) return;
    if (e.type === 'focusin' && !target.matches(':focus-visible')) return;
    const rect = target.getBoundingClientRect();
    railTip = { text: target.dataset.tip ?? '', x: rect.right + 8, y: rect.top + rect.height / 2 };
  }

  function hideRailTip(e: Event) {
    const from = (e.target as HTMLElement | null)?.closest('[data-tip]');
    const to = ((e as FocusEvent | PointerEvent).relatedTarget as HTMLElement | null)?.closest?.(
      '[data-tip]'
    );
    if (from && from === to) return;
    railTip = null;
  }

  $effect(() => {
    if (!collapsed) railTip = null;
  });
</script>

<!-- Both layers stay mounted so App's grid can cross-fade them; the hidden one is inert. -->
<!-- Tooltip handlers delegate pointer/focus from the rail's buttons; the aside itself is not interactive. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  class="sidebar rail"
  class:layer-hidden={!collapsed}
  inert={!collapsed}
  aria-label="Sidebar (collapsed)"
  onpointerover={showRailTip}
  onpointerout={hideRailTip}
  onfocusin={showRailTip}
  onfocusout={hideRailTip}
  onclick={() => (railTip = null)}
  onkeydown={(e) => {
    if (e.key === 'Escape') railTip = null;
  }}
>
  <div class="rail-group">
    <IconButton
      class="rail-btn"
      size="md"
      ariaLabel="Expand sidebar"
      title=""
      data-sidebar-toggle
      data-tip={`Expand sidebar (${mod}B)`}
      aria-expanded="false"
      onclick={onToggleCollapsed}
    >
      <PanelLeftOpen size={16} aria-hidden="true" />
    </IconButton>
    <IconButton
      class="rail-btn"
      size="md"
      ariaLabel="New chat"
      title=""
      data-tip={`New chat (${mod}N)`}
      aria-keyshortcuts={isMac ? 'Meta+N' : 'Control+N'}
      onclick={() => store.newChat()}
    >
      <Plus size={16} aria-hidden="true" />
    </IconButton>
    <IconButton
      class="rail-btn"
      size="md"
      ariaLabel="Search chats"
      title=""
      data-tip={`Search chats (${mod}K)`}
      aria-keyshortcuts={isMac ? 'Meta+K' : 'Control+K'}
      onclick={() => (store.searchOpen = true)}
    >
      <Search size={15} aria-hidden="true" />
    </IconButton>
    <IconButton
      class="rail-btn"
      size="md"
      active={!teamView && store.sidebarTab === 'inbox'}
      ariaLabel={inboxTabLabel}
      title=""
      data-tip={inboxTabLabel}
      onclick={onOpenInbox}
    >
      <Inbox size={16} aria-hidden="true" />
      {#if inboxCount > 0}
        <span class="rail-badge" aria-hidden="true">{inboxCount}</span>
      {/if}
    </IconButton>
    <IconButton
      class="rail-btn"
      size="md"
      active={teamView}
      ariaLabel={teamTabLabel}
      title=""
      aria-current={teamView ? 'page' : undefined}
      data-tip={teamView ? 'Back to chat' : 'Bots'}
      onclick={() => (teamView ? store.showChatWorkspace() : store.showTeamWorkspace())}
    >
      <Bot size={16} aria-hidden="true" />
      {#if teamStore.pendingCount > 0}
        <span class="rail-badge" aria-hidden="true">{teamStore.pendingCount}</span>
      {:else if teamUnread}
        <span class="rail-unread" aria-hidden="true"></span>
      {/if}
    </IconButton>
  </div>

  {#if pinnedChats.length > 0}
    <ul class="rail-group rail-pins" role="list" aria-label="Pinned chats">
      {#each pinnedChats as chat (chat.id)}
        {@const active = !teamView && store.activeChatId === chat.id}
        {@const unread = !active && store.isChatUnread(chat.id)}
        {@const attention = swarmStore.attentionCountForChat(chat.id)}
        {@const status = getChatStatus(chat.id)}
        <li>
          <IconButton
            class="rail-btn rail-chat"
            size="md"
            {active}
            ariaLabel={`${chat.title}${unread ? ', unread' : ''}${attention > 0 ? `, ${attention} clank members need attention` : ''}`}
            title=""
            aria-current={active ? 'page' : undefined}
            data-tip={chat.title}
            onclick={() => void store.selectChat(chat.id)}
          >
            {#if status === 'running' || status === 'needs_input'}
              <ChatStatusIcon {status} seed={chat.id} size={16} />
            {:else}
              <span class="rail-chat-initial" aria-hidden="true">
                {(chat.title || 'C').trim().charAt(0).toUpperCase()}
              </span>
            {/if}
            {#if attention > 0}
              <span class="rail-attention" aria-hidden="true">▲</span>
            {:else if unread}
              <span class="rail-unread" aria-hidden="true"></span>
            {/if}
          </IconButton>
        </li>
      {/each}
    </ul>
  {/if}

  <div class="rail-group">
    {#if appUpdate}
      <IconButton
        class="rail-btn rail-update-btn"
        size="md"
        disabled={appUpdate.busy}
        ariaLabel={appUpdate.ariaLabel}
        title=""
        data-tip={appUpdate.tooltip}
        onclick={() => void store.runAppUpdateAction()}
      >
        {#if appUpdate.busy}
          <Loader2 size={15} class="rail-update-spin" aria-hidden="true" />
        {:else if appUpdate.isError}
          <AlertTriangle size={15} aria-hidden="true" />
        {:else}
          <Download size={15} aria-hidden="true" />
          <span class="rail-update-dot" aria-hidden="true"></span>
        {/if}
      </IconButton>
    {/if}
    {#if devBackendUpdate}
      <IconButton
        class="rail-btn rail-update-btn"
        size="md"
        disabled={devBackendUpdate.busy}
        ariaLabel={devBackendUpdate.ariaLabel}
        title=""
        data-tip={devBackendUpdate.tooltip}
        onclick={() => void store.reloadDevBackend()}
      >
        {#if devBackendUpdate.busy}
          <Loader2 size={15} class="rail-update-spin" aria-hidden="true" />
        {:else if devBackendUpdate.isError}
          <AlertTriangle size={15} aria-hidden="true" />
        {:else}
          <RefreshCw size={15} aria-hidden="true" />
          <span class="rail-update-dot" aria-hidden="true"></span>
        {/if}
      </IconButton>
    {/if}
    {#if agentUpdate}
      <IconButton
        class="rail-btn rail-update-btn"
        size="md"
        disabled={store.updatingAgents}
        ariaLabel={agentUpdate.ariaLabel}
        title=""
        data-tip={agentUpdate.tooltip}
        onclick={() => void store.updateOutdatedAgents()}
      >
        {#if store.updatingAgents}
          <Loader2 size={15} class="rail-update-spin" aria-hidden="true" />
        {:else}
          <span
            class="rail-update-icons"
            class:dual={agentUpdate.brands.length > 1}
            aria-hidden="true"
          >
            {#each agentUpdate.brands as brand (brand)}
              <BrandLogo {brand} size={agentUpdate.brands.length > 1 ? 11 : 15} />
            {/each}
          </span>
          <span class="rail-update-dot" aria-hidden="true"></span>
        {/if}
      </IconButton>
    {/if}
    <IconButton
      class="rail-btn"
      size="md"
      ariaLabel={`Settings, ${providerLabel.toLowerCase()}`}
      title=""
      aria-keyshortcuts={isMac ? 'Meta+,' : 'Control+,'}
      data-tip={`Settings (${mod},) · ${providerLabel}`}
      onclick={() => (store.settingsOpen = true)}
    >
      <Settings size={16} aria-hidden="true" />
      <span class="rail-dot" class:online={store.anyProviderAvailable} aria-hidden="true"></span>
    </IconButton>
  </div>
</aside>

{#if railTip && collapsed}
  <div
    class="rail-tip"
    aria-hidden="true"
    style:left={`${railTip.x}px`}
    style:top={`${railTip.y}px`}
  >
    {railTip.text}
  </div>
{/if}

<style>
  /* Shares .sidebar layer geometry with Sidebar.svelte's full layer (both absolutely stacked in
     App's .sidebar-slot); only the rail-specific overrides live here. */
  .sidebar {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    width: 52px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 4px 6px 10px;
    background: var(--bg-sidebar);
    overflow: hidden;
    user-select: none;
    transition: opacity var(--dur-slow, 280ms) var(--ease-in-out);
  }

  .sidebar.layer-hidden {
    opacity: 0;
    pointer-events: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .sidebar {
      transition: none;
    }
  }

  .rail-group {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }

  .rail-pins {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .rail :global(.rail-btn) {
    position: relative;
    width: 34px;
    height: 34px;
  }

  .rail-chat-initial {
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    color: var(--text-secondary);
  }

  :global(.rail-chat.active) .rail-chat-initial,
  :global(.rail-chat:hover) .rail-chat-initial {
    color: var(--text-primary);
  }

  .rail-badge {
    position: absolute;
    top: 2px;
    right: 1px;
    min-width: 15px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--accent-color);
    color: var(--text-on-accent);
    font-size: 9.5px;
    font-weight: 700;
    line-height: 15px;
    text-align: center;
    box-shadow: 0 0 0 2px var(--bg-sidebar);
    box-sizing: border-box;
  }

  .rail-unread {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--unread-dot);
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  .rail-attention {
    position: absolute;
    top: 2px;
    right: 2px;
    font-size: 9px;
    line-height: 1;
    color: var(--warning);
    text-shadow: 0 0 2px var(--bg-sidebar);
  }

  .rail-dot {
    position: absolute;
    right: 6px;
    bottom: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warning);
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  .rail-dot.online {
    background: var(--success);
  }

  .rail-update-icons {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 2px;
  }

  .rail-update-dot {
    position: absolute;
    top: 5px;
    right: 5px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-color);
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  .rail :global(.rail-update-spin) {
    color: var(--accent-text);
    animation: rail-update-rotate var(--dur-spin, 1s) linear infinite;
  }

  @keyframes rail-update-rotate {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .rail :global(.rail-update-spin) {
      animation: none;
    }
  }

  .rail-tip {
    position: fixed;
    z-index: var(--z-popover);
    transform: translateY(-50%);
    max-width: 240px;
    padding: 4px 8px;
    border-radius: var(--radius-sm, 6px);
    background: var(--bg-elevated);
    border: none;
    box-shadow: var(--shadow-pop);
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
    animation: rail-tip-in var(--motion-fast, 120ms) var(--ease-out);
  }

  @keyframes rail-tip-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .rail-tip {
      animation: none;
    }
  }
</style>
