<script lang="ts">
  import { tick } from 'svelte';
  import {
    Plus,
    Search,
    Settings,
    Pin,
    Archive,
    ArchiveRestore,
    Trash2,
    Pencil,
    PanelLeftClose,
    PanelLeftOpen,
    Users,
    Play,
    Cloud,
    Laptop,
    UserPlus
  } from 'lucide-svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import RobotAvatar from './RobotAvatar.svelte';
  import TeamPersonaModal from './TeamPersonaModal.svelte';
  import { teamStore } from '../stores/team.svelte';
  import {
    PERSONA_HEALTH_LABELS,
    personaHealth,
    personaRuntimeDescription,
    personaRuntimeLabel
  } from '../teamDisplay';
  import type { SidebarTab } from '../uiState';
  import {
    collectChatIdsNeedingInput,
    deriveChatSessionStatus,
    type ChatSessionStatus
  } from '../chatStatus';
  import { store } from '../stores/app.svelte';
  import type { Chat } from '../types';

  interface Props {
    collapsed?: boolean;
    onToggleCollapsed?: () => void;
  }

  let { collapsed = false, onToggleCollapsed }: Props = $props();

  interface ChatGroup {
    key: string;
    label: string;
    chats: Chat[];
  }

  const DAY_MS = 86_400_000;

  let renamingChatId = $state<string | null>(null);
  let renameDraft = $state('');
  let showArchived = $state(false);
  let confirmingDeleteId = $state<string | null>(null);
  let focusedChatId = $state<string | null>(null);
  let scrollEl = $state<HTMLElement | null>(null);
  let now = $state(Date.now());
  let tablistEl = $state<HTMLDivElement | null>(null);
  let teamListEl = $state<HTMLUListElement | null>(null);
  let newBotOpen = $state(false);

  const SIDEBAR_TABS: { id: SidebarTab; label: string }[] = [
    { id: 'chats', label: 'Chats' },
    { id: 'team', label: 'Team' }
  ];

  const teamView = $derived(store.workspaceView === 'team');
  const teamUnread = $derived(!teamView && teamStore.hasUnread);
  const teamTabLabel = $derived.by(() => {
    const parts = ['Team'];
    if (teamStore.pendingCount > 0) parts.push(`${teamStore.pendingCount} pending`);
    if (teamUnread) parts.push('new messages');
    return parts.join(', ');
  });
  const isRemoteBrain = $derived(teamStore.brainConfig.mode === 'remote');
  const brainTone = $derived.by((): 'ok' | 'warn' | 'bad' => {
    const status = teamStore.connectionStatus;
    if (status === 'connected') return 'ok';
    if (status === 'connecting') return 'warn';
    if (status === 'error') return 'bad';
    return isRemoteBrain ? 'bad' : 'ok';
  });

  function selectSidebarTab(tab: SidebarTab) {
    if (tab === 'team') {
      store.openTeam(teamStore.selectedPersona);
      return;
    }
    store.sidebarTab = 'chats';
    store.showChatWorkspace();
  }

  function handleSidebarTabKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % SIDEBAR_TABS.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + SIDEBAR_TABS.length) % SIDEBAR_TABS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = SIDEBAR_TABS.length - 1;
    else return;
    e.preventDefault();
    selectSidebarTab(SIDEBAR_TABS[nextIdx].id);
    tablistEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[nextIdx]?.focus();
  }

  function handleTeamListKeydown(e: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const buttons = Array.from(teamListEl?.querySelectorAll<HTMLButtonElement>('.sb-team-btn') ?? []);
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
      store.showToast(err instanceof Error && err.message ? err.message : 'Team check failed', {
        variant: 'error'
      });
    }
  }

  $effect(() => {
    const handle = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(handle);
  });

  const waitingChatIds = $derived(
    collectChatIdsNeedingInput(store.pendingPermissions, store.pendingApprovals)
  );

  const mainChats = $derived(store.chats.filter((c) => !c.parent_chat_id));
  const activeChats = $derived(mainChats.filter((c) => !c.archived));
  const pinnedChats = $derived(activeChats.filter((c) => c.pinned));
  const recentChats = $derived(activeChats.filter((c) => !c.pinned));
  const archivedChats = $derived(mainChats.filter((c) => Boolean(c.archived)));

  const groups = $derived.by<ChatGroup[]>(() => {
    if (showArchived) {
      return [{ key: 'archived', label: `Archived (${archivedChats.length})`, chats: archivedChats }];
    }
    const startOfToday = new Date(now);
    startOfToday.setHours(0, 0, 0, 0);
    const todayMs = startOfToday.getTime();
    const yesterdayMs = todayMs - DAY_MS;
    const today: Chat[] = [];
    const yesterday: Chat[] = [];
    const earlier: Chat[] = [];
    for (const chat of recentChats) {
      const t = chatTime(chat);
      if (t >= todayMs) today.push(chat);
      else if (t >= yesterdayMs) yesterday.push(chat);
      else earlier.push(chat);
    }
    return [
      { key: 'pinned', label: 'Pinned', chats: pinnedChats },
      { key: 'today', label: 'Today', chats: today },
      { key: 'yesterday', label: 'Yesterday', chats: yesterday },
      { key: 'earlier', label: 'Earlier', chats: earlier }
    ].filter((g) => g.chats.length > 0);
  });

  const orderedChatIds = $derived(groups.flatMap((g) => g.chats.map((c) => c.id)));

  /** The one row that is reachable with Tab (roving tabindex). */
  const tabStopId = $derived.by(() => {
    if (focusedChatId && orderedChatIds.includes(focusedChatId)) return focusedChatId;
    if (store.activeChatId && orderedChatIds.includes(store.activeChatId)) return store.activeChatId;
    return orderedChatIds[0] ?? null;
  });

  const confirmingChat = $derived(
    confirmingDeleteId ? (mainChats.find((c) => c.id === confirmingDeleteId) ?? null) : null
  );

  const providerLabel = $derived(
    store.anyProviderAvailable ? 'Provider connected' : 'Setup needed'
  );

  $effect(() => {
    if (showArchived && archivedChats.length === 0) {
      showArchived = false;
    }
  });

  function chatTime(chat: Chat): number {
    const t = Date.parse(chat.last_message_at || chat.updated_at || chat.created_at || '');
    return Number.isNaN(t) ? 0 : t;
  }

  function relativeTime(chat: Chat): { short: string; full: string } | null {
    const t = chatTime(chat);
    if (!t) return null;
    const date = new Date(t);
    const full = date.toLocaleString();
    const diff = Math.max(0, now - t);
    if (diff < 60_000) return { short: 'now', full };
    if (diff < 3_600_000) return { short: `${Math.floor(diff / 60_000)}m`, full };
    if (diff < DAY_MS) return { short: `${Math.floor(diff / 3_600_000)}h`, full };
    if (diff < 7 * DAY_MS) return { short: `${Math.floor(diff / DAY_MS)}d`, full };
    return { short: date.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }), full };
  }

  function getChatStatus(chatId: string): ChatSessionStatus {
    return deriveChatSessionStatus({
      isStreaming: store.isChatStreaming(chatId),
      hasPendingInput: waitingChatIds.has(chatId)
    });
  }

  function focusAndSelect(node: HTMLInputElement) {
    requestAnimationFrame(() => {
      node.focus();
      node.select();
    });
  }

  function chatButton(chatId: string): HTMLButtonElement | null {
    return scrollEl?.querySelector<HTMLButtonElement>(
      `.sb-chat-btn[data-chat-id="${CSS.escape(chatId)}"]`
    ) ?? null;
  }

  function focusChat(chatId: string | undefined) {
    if (!chatId) return;
    focusedChatId = chatId;
    chatButton(chatId)?.focus();
  }

  function startRename(chat: Chat) {
    confirmingDeleteId = null;
    renamingChatId = chat.id;
    renameDraft = chat.title;
  }

  async function finishRename(chatId: string, save: boolean, restoreFocus: boolean) {
    if (renamingChatId !== chatId) return;
    const val = renameDraft.trim();
    renamingChatId = null;
    if (restoreFocus) {
      await tick();
      focusChat(chatId);
    }
    if (save && val) {
      await store.renameChat(chatId, val);
    }
  }

  async function handlePermanentDelete(chatId: string) {
    if (confirmingDeleteId !== chatId) {
      confirmingDeleteId = chatId;
      return;
    }
    confirmingDeleteId = null;
    const idx = orderedChatIds.indexOf(chatId);
    const nextId = orderedChatIds[idx + 1] ?? orderedChatIds[idx - 1];
    await store.deleteChat(chatId);
    await tick();
    focusChat(nextId);
  }

  function disarmDeleteOnFocusOut(chatId: string, e: FocusEvent) {
    if (confirmingDeleteId !== chatId) return;
    const row = e.currentTarget as HTMLElement;
    if (e.relatedTarget instanceof Node && row.contains(e.relatedTarget)) return;
    confirmingDeleteId = null;
  }

  function handleRowKeydown(chat: Chat, e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const target = e.target as HTMLElement;
    const row = e.currentTarget as HTMLElement;
    const onChatBtn = target.classList.contains('sb-chat-btn');
    const idx = orderedChatIds.indexOf(chat.id);
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        focusChat(orderedChatIds[Math.min(idx + 1, orderedChatIds.length - 1)]);
        break;
      case 'ArrowUp':
        e.preventDefault();
        focusChat(orderedChatIds[Math.max(idx - 1, 0)]);
        break;
      case 'Home':
        e.preventDefault();
        focusChat(orderedChatIds[0]);
        break;
      case 'End':
        e.preventDefault();
        focusChat(orderedChatIds.at(-1));
        break;
      case 'ArrowRight':
      case 'ArrowLeft': {
        e.preventDefault();
        const items = [
          ...row.querySelectorAll<HTMLButtonElement>('.sb-chat-btn, .sb-mini-btn')
        ];
        const pos = items.indexOf(target as HTMLButtonElement);
        const next = e.key === 'ArrowRight' ? pos + 1 : pos - 1;
        items[Math.max(0, Math.min(items.length - 1, next))]?.focus();
        break;
      }
      case 'F2':
        if (!chat.archived) {
          e.preventDefault();
          startRename(chat);
        }
        break;
      case 'Escape':
        if (!onChatBtn || confirmingDeleteId === chat.id) {
          e.preventDefault();
          e.stopPropagation();
          confirmingDeleteId = null;
          focusChat(chat.id);
        }
        break;
    }
  }
</script>
{#snippet chatRow(chat: Chat, archived: boolean)}
  {@const active = store.activeChatId === chat.id}
  {@const status = getChatStatus(chat.id)}
  {@const confirming = confirmingDeleteId === chat.id}
  {@const time = relativeTime(chat)}
  <!-- Key/focus events are delegated from the row's buttons; the <li> itself is never focusable. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <li
    class="sb-item"
    class:active
    class:confirming
    onmouseleave={() => {
      if (confirming) confirmingDeleteId = null;
    }}
    onfocusout={(e) => disarmDeleteOnFocusOut(chat.id, e)}
    onkeydown={(e) => handleRowKeydown(chat, e)}
  >
    {#if renamingChatId === chat.id}
      <input
        use:focusAndSelect
        class="sb-rename-input"
        bind:value={renameDraft}
        aria-label="Rename chat"
        onblur={() => void finishRename(chat.id, true, false)}
        onkeydown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') void finishRename(chat.id, true, true);
          else if (e.key === 'Escape') {
            e.preventDefault();
            void finishRename(chat.id, false, true);
          }
        }}
      />
    {:else}
      <button
        type="button"
        class="sb-chat-btn"
        data-chat-id={chat.id}
        tabindex={tabStopId === chat.id ? 0 : -1}
        aria-current={active ? 'page' : undefined}
        aria-busy={status === 'running' ? 'true' : undefined}
        onfocus={() => (focusedChatId = chat.id)}
        onclick={() => void store.selectChat(chat.id)}
      >
        <ChatStatusIcon {status} seed={chat.id} size={15} class="sb-status-icon" />
        <span class="sb-chat-title">{chat.title}</span>
        {#if time}
          <time class="sb-chat-time" datetime={new Date(chatTime(chat)).toISOString()} title={time.full}>
            {time.short}
          </time>
        {/if}
      </button>
      <div class="sb-row-actions">
        {#if archived}
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title="Restore chat"
            aria-label={`Restore ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.unarchiveChat(chat.id);
            }}
          >
            <ArchiveRestore size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn danger"
            class:confirming
            tabindex="-1"
            title={confirming ? 'Click again to delete permanently' : 'Delete permanently'}
            aria-label={confirming
              ? `Confirm permanent delete of ${chat.title}`
              : `Delete ${chat.title} permanently`}
            onclick={(e) => {
              e.stopPropagation();
              void handlePermanentDelete(chat.id);
            }}
          >
            <Trash2 size={12} aria-hidden="true" />
            {#if confirming}
              <span class="sb-confirm-label" aria-hidden="true">Confirm?</span>
            {/if}
          </button>
        {:else}
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title={chat.pinned ? 'Unpin' : 'Pin'}
            aria-label={chat.pinned ? `Unpin ${chat.title}` : `Pin ${chat.title}`}
            aria-pressed={chat.pinned}
            onclick={(e) => {
              e.stopPropagation();
              void store.togglePinChat(chat.id);
            }}
          >
            <Pin size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title="Rename (F2)"
            aria-label={`Rename ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              startRename(chat);
            }}
          >
            <Pencil size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title="Archive"
            aria-label={`Archive ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.archiveChat(chat.id);
            }}
          >
            <Archive size={12} aria-hidden="true" />
          </button>
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

{#if collapsed}
  <aside class="sidebar rail" aria-label="Sidebar (collapsed)">
    <div class="rail-group">
      <button
        type="button"
        class="sb-icon-btn"
        onclick={() => onToggleCollapsed?.()}
        title="Expand sidebar (Cmd+B)"
        aria-label="Expand sidebar"
        aria-expanded="false"
      >
        <PanelLeftOpen size={16} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="sb-icon-btn"
        onclick={() => store.newChat()}
        title="New Chat (Cmd+N)"
        aria-label="New Chat"
      >
        <Plus size={16} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="sb-icon-btn"
        onclick={() => (store.searchOpen = true)}
        title="Search chats (Cmd+K)"
        aria-label="Search chats"
      >
        <Search size={15} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="sb-icon-btn rail-team"
        class:active={teamView}
        aria-current={teamView ? 'page' : undefined}
        onclick={() => (teamView ? store.showChatWorkspace() : store.openTeam('all'))}
        title={teamView ? 'Back to chat' : 'Team'}
        aria-label={teamTabLabel}
      >
        <Users size={16} aria-hidden="true" />
        {#if teamStore.pendingCount > 0}
          <span class="rail-badge" aria-hidden="true">{teamStore.pendingCount}</span>
        {:else if teamUnread}
          <span class="rail-unread" aria-hidden="true"></span>
        {/if}
      </button>
    </div>

    {#if pinnedChats.length > 0}
      <ul class="rail-group rail-pins" aria-label="Pinned chats">
        {#each pinnedChats as chat (chat.id)}
          <li>
            <button
              type="button"
              class="sb-icon-btn rail-chat"
              class:active={!teamView && store.activeChatId === chat.id}
              aria-current={!teamView && store.activeChatId === chat.id ? 'page' : undefined}
              aria-label={chat.title}
              title={chat.title}
              onclick={() => void store.selectChat(chat.id)}
            >
              <ChatStatusIcon status={getChatStatus(chat.id)} seed={chat.id} size={16} />
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    <div class="rail-group rail-footer">
      <button
        type="button"
        class="sb-icon-btn rail-settings"
        onclick={() => (store.settingsOpen = true)}
        aria-label={`Settings, ${providerLabel.toLowerCase()}`}
        title={`Settings · ${providerLabel}`}
      >
        <Settings size={16} aria-hidden="true" />
        <span class="status-dot rail-dot" class:online={store.anyProviderAvailable} aria-hidden="true"
        ></span>
      </button>
    </div>
  </aside>
{:else}
  <aside class="sidebar" style:width={`${store.sidebarWidth}px`} aria-label="Sidebar">
    <div class="sb-top">
      <div
        bind:this={tablistEl}
        class="sb-tabs"
        role="tablist"
        aria-label="Sidebar sections"
      >
        {#each SIDEBAR_TABS as tab, idx (tab.id)}
          {@const selected = store.sidebarTab === tab.id}
          <button
            type="button"
            role="tab"
            id={`sidebar-tab-${tab.id}`}
            class="sb-tab"
            class:active={selected}
            aria-selected={selected}
            aria-controls={`sidebar-panel-${tab.id}`}
            aria-label={tab.id === 'team' ? teamTabLabel : undefined}
            tabindex={selected ? 0 : -1}
            onclick={() => selectSidebarTab(tab.id)}
            onkeydown={(e) => handleSidebarTabKeydown(e, idx)}
          >
            <span>{tab.label}</span>
            {#if tab.id === 'team'}
              {#if teamStore.pendingCount > 0}
                <span class="sb-tab-badge" aria-hidden="true">{teamStore.pendingCount}</span>
              {/if}
              {#if teamUnread}
                <span class="sb-tab-unread" aria-hidden="true"></span>
              {/if}
            {/if}
          </button>
        {/each}
      </div>
      <button
        type="button"
        class="sb-icon-btn"
        onclick={() => onToggleCollapsed?.()}
        title="Collapse sidebar (Cmd+B)"
        aria-label="Collapse sidebar"
        aria-expanded="true"
      >
        <PanelLeftClose size={15} aria-hidden="true" />
      </button>
    </div>

    {#if store.sidebarTab === 'chats'}
    <div
      id="sidebar-panel-chats"
      class="sb-panel"
      role="tabpanel"
      aria-labelledby="sidebar-tab-chats"
    >
      <div class="sb-actions">
        <button
          type="button"
          class="sb-new-btn"
          onclick={() => store.newChat()}
          title="New Chat (Cmd+N)"
        >
          <Plus size={14} aria-hidden="true" />
          <span>New Chat</span>
        </button>
        <button
          type="button"
          class="sb-icon-btn"
          onclick={() => (store.searchOpen = true)}
          title="Search chats (Cmd+K)"
          aria-label="Search chats"
        >
          <Search size={15} aria-hidden="true" />
        </button>
      </div>

      <nav class="sb-scroll" aria-label="Chats" bind:this={scrollEl}>
        {#if !showArchived && archivedChats.length > 0}
          <div class="sb-archived-link">
            <button
              type="button"
              class="sb-filter-btn"
              onclick={() => (showArchived = true)}
              title="View archived chats"
            >
              Archived ({archivedChats.length})
            </button>
          </div>
        {/if}

        {#if groups.length === 0}
          <div class="sb-empty">{showArchived ? 'No archived chats' : 'No chats yet'}</div>
        {/if}

        {#each groups as group (group.key)}
          <section class="sb-section" aria-labelledby={`sb-group-${group.key}`}>
            <div class="sb-section-hdr">
              <h2 class="sb-section-label" id={`sb-group-${group.key}`}>{group.label}</h2>
              {#if group.key === 'archived'}
                <button
                  type="button"
                  class="sb-filter-btn active"
                  onclick={() => (showArchived = false)}
                >
                  Back
                </button>
              {/if}
            </div>
            <ul class="sb-list" role="list">
              {#each group.chats as chat (chat.id)}
                {@render chatRow(chat, group.key === 'archived')}
              {/each}
            </ul>
          </section>
        {/each}
      </nav>

      <div class="sr-only" aria-live="polite">
        {confirmingChat
          ? `Press delete again to permanently delete ${confirmingChat.title}. Press Escape to cancel.`
          : ''}
      </div>
    </div>
    {:else}
    <div
      id="sidebar-panel-team"
      class="sb-panel"
      role="tabpanel"
      aria-labelledby="sidebar-tab-team"
    >
      <nav class="sb-scroll" aria-label="Team personas">
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <ul class="sb-list" bind:this={teamListEl} onkeydown={handleTeamListKeydown}>
          <li class="sb-item" class:active={teamView && teamStore.selectedPersona === 'all'}>
            <button
              type="button"
              class="sb-team-btn"
              aria-current={teamView && teamStore.selectedPersona === 'all' ? 'page' : undefined}
              aria-label={`All Team, ${teamStore.personas.length} personas${teamStore.pendingCount > 0 ? `, ${teamStore.pendingCount} pending` : ''}`}
              onclick={() => store.openTeam('all')}
            >
              <span class="sb-team-avatar all" aria-hidden="true">
                <Users size={13} />
              </span>
              <span class="sb-team-text">
                <span class="sb-team-name">All Team</span>
                <span class="sb-team-role">
                  {teamStore.personas.length}
                  {teamStore.personas.length === 1 ? 'persona' : 'personas'}
                </span>
              </span>
              {#if teamStore.pendingCount > 0}
                <span class="sb-count" aria-hidden="true">{teamStore.pendingCount}</span>
              {/if}
            </button>
          </li>

          {#each teamStore.personas as persona (persona.id)}
            {@const running = teamStore.isPersonaRunning(persona.id)}
            {@const health = personaHealth(persona, running)}
            {@const pending = teamStore.pendingCountByPersona(persona.id)}
            {@const selected = teamView && teamStore.selectedPersona === persona.id}
            {@const runtimeLabel = personaRuntimeLabel(persona, store.agents)}
            <li class="sb-item" class:active={selected} class:off={!persona.enabled}>
              <button
                type="button"
                class="sb-team-btn"
                aria-current={selected ? 'page' : undefined}
                aria-label={`${persona.name}, ${persona.role}, ${personaRuntimeDescription(persona, store.agents)}, ${PERSONA_HEALTH_LABELS[health]}${pending > 0 ? `, ${pending} pending` : ''}`}
                title={persona.lastError ? `Last run failed: ${persona.lastError}` : undefined}
                onclick={() => store.openTeam(persona.id)}
              >
                <span class="sb-team-avatar" aria-hidden="true">
                  <RobotAvatar
                    avatar={persona.avatar}
                    personaId={persona.id}
                    name={persona.name}
                    initials={persona.initials}
                    accent={persona.accent}
                    size={26}
                    rounded="rounded"
                  />
                  <span class="sb-team-dot" data-health={health}></span>
                </span>
                <span class="sb-team-text">
                  <span class="sb-team-name-row">
                    <span class="sb-team-name">{persona.name}</span>
                    <span class="sb-runtime" data-runtime={persona.runtime} aria-hidden="true">
                      {runtimeLabel}
                    </span>
                  </span>
                  <span class="sb-team-role">{persona.role}</span>
                </span>
                {#if pending > 0}
                  <span class="sb-count" aria-hidden="true">{pending}</span>
                {/if}
              </button>
            </li>
          {/each}
        </ul>

        {#if teamStore.personas.length === 0}
          <div class="sb-empty">
            {#if teamStore.isLoading}
              Loading team…
            {:else if teamStore.connectionStatus === 'error'}
              Team brain unreachable
            {:else}
              No personas yet
            {/if}
          </div>
        {/if}
      </nav>

      <div class="sb-team-actions">
        <div class="sb-team-action-row">
          <button
            type="button"
            class="sb-new-btn"
            aria-haspopup="dialog"
            onclick={() => (newBotOpen = true)}
          >
            <UserPlus size={14} aria-hidden="true" />
            <span>New Bot</span>
          </button>
          <button
            type="button"
            class="sb-new-btn"
            onclick={() => void runTeamCheck()}
            disabled={teamStore.isAnyRunning || teamStore.personas.length === 0}
            aria-busy={teamStore.isAnyRunning}
            title="Run a check for all enabled personas"
          >
            {#if teamStore.isAnyRunning}
              <span class="sb-spinner" aria-hidden="true"></span>
              <span>Checking…</span>
            {:else}
              <Play size={12} aria-hidden="true" />
              <span>Run Check</span>
            {/if}
          </button>
        </div>
        <button
          type="button"
          class="sb-brain-pill"
          data-tone={brainTone}
          onclick={openBrainSettings}
          aria-label={`Team brain: ${isRemoteBrain ? 'Cloud Brain' : 'Local'}, ${teamStore.connectionStatus}. Open brain settings`}
          title={isRemoteBrain && teamStore.brainConfig.remoteUrl
            ? teamStore.brainConfig.remoteUrl
            : 'Personas run on this Mac'}
        >
          <span class="sb-brain-dot" aria-hidden="true"></span>
          {#if isRemoteBrain}
            <Cloud size={12} aria-hidden="true" />
          {:else}
            <Laptop size={12} aria-hidden="true" />
          {/if}
          <span>{isRemoteBrain ? 'Cloud Brain' : 'Local'}</span>
          <span class="sb-brain-status">{teamStore.connectionStatus}</span>
        </button>
      </div>
    </div>
    {/if}

    <div class="sb-footer">
      <button
        type="button"
        class="sb-settings-btn"
        onclick={() => (store.settingsOpen = true)}
        title="Settings (Cmd+,)"
      >
        <Settings size={15} aria-hidden="true" />
        <span>Settings</span>
        <span class="sb-status-chip" class:online={store.anyProviderAvailable}>
          <span class="status-dot" class:online={store.anyProviderAvailable} aria-hidden="true"></span>
          <span class="sb-status-text">{store.anyProviderAvailable ? 'Connected' : 'Setup needed'}</span>
        </span>
      </button>
    </div>
  </aside>
{/if}

{#if newBotOpen}
  <TeamPersonaModal startNew onClose={() => (newBotOpen = false)} />
{/if}

<style>
  .sidebar {
    width: 248px;
    min-width: 180px;
    max-width: calc(100% - 320px);
    flex-shrink: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-sidebar);
    padding: 4px 10px 10px;
    gap: 10px;
    overflow: hidden;
    user-select: none;
  }

  .sidebar.rail {
    width: 52px;
    min-width: 52px;
    padding: 4px 6px 10px;
    align-items: center;
    justify-content: space-between;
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

  .rail .sb-icon-btn {
    width: 34px;
    height: 34px;
  }

  .rail-chat.active {
    background: var(--bg-selected);
    color: var(--text-strong);
  }

  .rail-settings {
    position: relative;
  }

  .rail-dot {
    position: absolute;
    right: 6px;
    bottom: 6px;
    margin: 0;
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  .sb-top {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px;
    -webkit-app-region: no-drag;
  }

  .sb-tabs {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--sidebar-row-hover);
    border: 1px solid var(--border-subtle);
  }

  .sb-tab {
    position: relative;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, box-shadow 120ms ease;
  }

  .sb-tab:hover {
    color: var(--text-primary);
  }

  .sb-tab.active {
    background: var(--bg-surface);
    color: var(--text-strong);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  }

  .sb-tab:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-tab-badge,
  .sb-count {
    min-width: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 16px;
    text-align: center;
    font-variant-numeric: tabular-nums;
    box-sizing: border-box;
  }

  .sb-tab-unread {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-color);
  }

  .sb-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sb-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px;
  }

  .sb-team-btn {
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

  .sb-team-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .sb-team-avatar {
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

  .sb-team-avatar.all {
    background: var(--accent-soft);
    color: var(--accent-color);
    border: 1px solid var(--accent-border);
    box-sizing: border-box;
  }

  .sb-item.off .sb-team-avatar {
    opacity: 0.5;
  }

  .sb-team-dot {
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

  .sb-item.active .sb-team-dot {
    border-color: var(--bg-selected);
  }

  .sb-team-dot[data-health='idle'] {
    --health: var(--warning);
  }

  .sb-team-dot[data-health='off'] {
    --health: var(--text-muted);
  }

  .sb-team-dot[data-health='error'] {
    --health: var(--danger);
  }

  .sb-team-dot[data-health='running'] {
    --health: var(--accent-color);
    animation: sb-pulse 1.2s ease-in-out infinite;
  }

  .sb-team-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .sb-team-name-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .sb-team-name {
    min-width: 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-team-role {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-runtime {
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
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-runtime[data-runtime='acp'] {
    color: var(--accent-color);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .sb-runtime[data-runtime='cursor'] {
    color: var(--warning);
    border-color: var(--warning-border);
    background: var(--warning-soft);
  }

  .sb-team-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 2px;
  }

  .sb-team-action-row {
    display: flex;
    gap: 6px;
  }

  .sb-new-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .sb-spinner {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid currentColor;
    border-right-color: transparent;
    animation: sb-spin 0.8s linear infinite;
  }

  .sb-brain-pill {
    --tone: var(--success);
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px 0 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .sb-brain-pill[data-tone='warn'] {
    --tone: var(--warning);
  }

  .sb-brain-pill[data-tone='bad'] {
    --tone: var(--danger);
  }

  .sb-brain-pill:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-brain-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-brain-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tone);
  }

  .sb-brain-status {
    color: var(--text-muted);
  }

  .rail-team {
    position: relative;
  }

  .rail-team.active {
    background: var(--bg-selected);
    color: var(--text-strong);
  }

  .rail-badge {
    position: absolute;
    top: 2px;
    right: 1px;
    min-width: 15px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #ffffff;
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
    background: var(--accent-color);
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  @keyframes sb-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }

  @keyframes sb-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sb-team-dot[data-health='running'],
    .sb-spinner {
      animation: none;
    }
  }

  .sb-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .sb-icon-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-icon-btn:focus-visible,
  .sb-new-btn:focus-visible,
  .sb-settings-btn:focus-visible,
  .sb-filter-btn:focus-visible,
  .sb-mini-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-chat-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .sb-new-btn {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    cursor: pointer;
  }

  .sb-new-btn:hover {
    background: var(--bg-surface-hover);
  }

  .sb-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-right: 2px;
  }

  .sb-section {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .sb-section-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 4px 8px 2px;
  }

  .sb-archived-link {
    display: flex;
    justify-content: flex-end;
    margin-bottom: -10px;
  }

  .sb-section-label {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .sb-filter-btn {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    padding: 1px 6px;
    border-radius: 5px;
    background: transparent;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .sb-filter-btn:hover,
  .sb-filter-btn.active {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-empty {
    font-size: 12px;
    color: var(--text-muted);
    padding: 6px 8px;
  }

  .sb-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sb-item {
    --sb-row-bg: var(--bg-sidebar);
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 7px;
  }

  .sb-item:hover,
  .sb-item:focus-within {
    --sb-row-bg: var(--sidebar-row-hover);
    background: var(--sidebar-row-hover);
  }

  .sb-item.active {
    --sb-row-bg: var(--bg-selected);
    background: var(--bg-selected);
  }

  .sb-chat-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 8px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }

  .sb-chat-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-chat-time {
    flex: none;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  /* Ready robots stay quiet in the list and perk up on hover / the active row. */
  .sb-chat-btn :global(.sb-status-icon.ready) {
    opacity: 0.7;
    transition: opacity 0.16s ease, color 0.16s ease;
  }

  .sb-item:hover :global(.sb-status-icon.ready),
  .sb-item:has(:focus-visible) :global(.sb-status-icon.ready),
  .sb-item.active :global(.sb-status-icon.ready) {
    opacity: 1;
    color: var(--text-primary);
  }

  /* Overlay instead of display:none so revealing actions never shrinks/re-ellipsizes the title. */
  .sb-row-actions {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 4px 0 28px;
    border-radius: 0 7px 7px 0;
    /* Opaque base under the translucent hover tint so the time label underneath is fully covered. */
    background:
      linear-gradient(to left, var(--sb-row-bg) 70%, transparent),
      linear-gradient(to left, var(--bg-sidebar) 70%, transparent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 100ms ease;
  }

  .sb-item:hover .sb-row-actions,
  .sb-item:focus-within .sb-row-actions,
  .sb-item.confirming .sb-row-actions {
    opacity: 1;
    pointer-events: auto;
  }

  .sb-mini-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .sb-mini-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .sb-mini-btn.danger:hover {
    color: var(--danger);
  }

  .sb-mini-btn.danger.confirming {
    width: auto;
    gap: 4px;
    padding: 0 6px;
    background: var(--danger-fill);
    color: var(--text-on-danger);
  }

  .sb-confirm-label {
    font-size: 11px;
    font-weight: 600;
  }

  .sb-rename-input {
    width: 100%;
    padding: 5px 8px;
    margin: 2px 4px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
    color: var(--text-primary);
    font-size: 13px;
  }

  .sb-footer {
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
  }

  .sb-settings-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
  }

  .sb-settings-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-status-chip {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--warning-border);
    background: var(--warning-soft);
    color: var(--warning);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
  }

  .sb-status-chip.online {
    border-color: transparent;
    background: transparent;
    color: var(--text-muted);
  }

  .status-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warning);
  }

  .status-dot.online {
    background: var(--success);
  }
</style>
