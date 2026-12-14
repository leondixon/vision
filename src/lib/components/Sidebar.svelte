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
    PanelLeftOpen
  } from 'lucide-svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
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
    </div>

    {#if pinnedChats.length > 0}
      <ul class="rail-group rail-pins" aria-label="Pinned chats">
        {#each pinnedChats as chat (chat.id)}
          <li>
            <button
              type="button"
              class="sb-icon-btn rail-chat"
              class:active={store.activeChatId === chat.id}
              aria-current={store.activeChatId === chat.id ? 'page' : undefined}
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
