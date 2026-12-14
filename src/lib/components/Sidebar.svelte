<script lang="ts">
  import {
    Plus,
    Search,
    Settings,
    Pin,
    Archive,
    ArchiveRestore,
    Trash2,
    Pencil
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { Chat } from '../types';

  type ChatStatus = 'waiting' | 'responding' | 'idle';

  let renamingChatId = $state<string | null>(null);
  let renameDraft = $state('');
  let showArchived = $state(false);
  let confirmingDeleteId = $state<string | null>(null);

  const waitingChatIds = $derived.by(() => {
    const ids = new Set<string>();
    for (const p of store.pendingPermissions) {
      if (p.chat_id) ids.add(p.chat_id);
    }
    for (const a of store.pendingApprovals) {
      if (a.status === 'pending' && a.chat_id) ids.add(a.chat_id);
    }
    return ids;
  });

  const projectColorById = $derived.by(() => {
    const map = new Map<string, string>();
    for (const p of store.projects) {
      map.set(p.id, p.color);
    }
    return map;
  });

  const activeChats = $derived(store.chats.filter((c) => !c.archived));
  const pinnedChats = $derived(activeChats.filter((c) => c.pinned));
  const recentChats = $derived(activeChats.filter((c) => !c.pinned));
  const archivedChats = $derived(store.chats.filter((c) => Boolean(c.archived)));

  $effect(() => {
    if (showArchived && archivedChats.length === 0) {
      showArchived = false;
    }
  });

  function getChatStatus(chatId: string): ChatStatus {
    if (waitingChatIds.has(chatId)) return 'waiting';
    if (store.isChatStreaming(chatId)) return 'responding';
    return 'idle';
  }

  function getChatStatusLabel(status: ChatStatus): string {
    if (status === 'waiting') return 'Waiting for approval';
    if (status === 'responding') return 'Responding…';
    return 'Idle';
  }

  function focusAndSelect(node: HTMLInputElement) {
    requestAnimationFrame(() => {
      node.focus();
      node.select();
    });
  }

  function startRename(chat: Chat, e: MouseEvent) {
    e.stopPropagation();
    confirmingDeleteId = null;
    renamingChatId = chat.id;
    renameDraft = chat.title;
  }

  async function commitRename(chatId: string) {
    const val = renameDraft.trim();
    renamingChatId = null;
    if (val) {
      await store.renameChat(chatId, val);
    }
  }

  async function handlePermanentDelete(chatId: string, e: MouseEvent) {
    e.stopPropagation();
    if (confirmingDeleteId !== chatId) {
      confirmingDeleteId = chatId;
      return;
    }
    confirmingDeleteId = null;
    await store.deleteChat(chatId);
  }
</script>

{#snippet chatRow(chat: Chat, archived: boolean)}
  {@const active = store.activeChatId === chat.id}
  {@const status = getChatStatus(chat.id)}
  {@const statusLabel = getChatStatusLabel(status)}
  {@const projColor = chat.project_id ? projectColorById.get(chat.project_id) : undefined}
  <li
    class="sb-item"
    class:active
    onmouseleave={() => {
      if (confirmingDeleteId === chat.id) confirmingDeleteId = null;
    }}
  >
    {#if renamingChatId === chat.id}
      <input
        use:focusAndSelect
        class="sb-rename-input"
        bind:value={renameDraft}
        aria-label="Rename chat"
        onblur={() => void commitRename(chat.id)}
        onkeydown={(e) => {
          if (e.key === 'Enter') void commitRename(chat.id);
          else if (e.key === 'Escape') {
            e.preventDefault();
            e.stopPropagation();
            renamingChatId = null;
          }
        }}
      />
    {:else}
      <button
        type="button"
        class="sb-chat-btn"
        aria-current={active ? 'page' : undefined}
        aria-busy={status === 'responding' ? 'true' : undefined}
        onclick={() => void store.selectChat(chat.id)}
      >
        {#if projColor}
          <span class="sb-proj-dot" style:background={projColor} aria-hidden="true"></span>
        {/if}
        <span class="sb-chat-title">{chat.title}</span>
        {#if status !== 'idle'}
          <span
            class="sb-status-dot {status}"
            title={statusLabel}
            aria-label={statusLabel}
          ></span>
        {/if}
      </button>
      <div class="sb-row-actions">
        {#if archived}
          <button
            type="button"
            class="sb-mini-btn"
            title="Restore chat"
            aria-label={`Restore ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.unarchiveChat(chat.id);
            }}
          >
            <ArchiveRestore size={12} />
          </button>
          <button
            type="button"
            class="sb-mini-btn danger"
            class:confirming={confirmingDeleteId === chat.id}
            title={confirmingDeleteId === chat.id ? 'Click again to delete permanently' : 'Delete permanently'}
            aria-label={confirmingDeleteId === chat.id
              ? `Confirm permanent delete of ${chat.title}`
              : `Delete ${chat.title} permanently`}
            onclick={(e) => void handlePermanentDelete(chat.id, e)}
          >
            <Trash2 size={12} />
          </button>
        {:else}
          <button
            type="button"
            class="sb-mini-btn"
            title={chat.pinned ? 'Unpin' : 'Pin'}
            aria-label={chat.pinned ? `Unpin ${chat.title}` : `Pin ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.togglePinChat(chat.id);
            }}
          >
            <Pin size={12} />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            title="Rename"
            aria-label={`Rename ${chat.title}`}
            onclick={(e) => startRename(chat, e)}
          >
            <Pencil size={12} />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            title="Archive"
            aria-label={`Archive ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.archiveChat(chat.id);
            }}
          >
            <Archive size={12} />
          </button>
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

<aside class="sidebar" style:width={`${store.sidebarWidth}px`} aria-label="Sidebar">
  <div class="sb-top">
    <button
      type="button"
      class="sb-new-btn"
      onclick={() => store.newChat()}
      title="New Chat (Cmd+N)"
      aria-label="New Chat"
    >
      <Plus size={14} />
      <span>New Chat</span>
    </button>
    <button
      type="button"
      class="sb-icon-btn"
      onclick={() => (store.searchOpen = true)}
      title="Search chats (Cmd+K)"
      aria-label="Search chats"
    >
      <Search size={15} />
    </button>
  </div>

  <div class="sb-scroll">
    {#if showArchived}
      <div class="sb-section">
        <div class="sb-section-hdr">
          <span class="sb-section-label">Archived ({archivedChats.length})</span>
          <button
            type="button"
            class="sb-filter-btn active"
            onclick={() => (showArchived = false)}
          >
            Back
          </button>
        </div>
        {#if archivedChats.length === 0}
          <div class="sb-empty">No archived chats</div>
        {:else}
          <ul class="sb-list" role="list">
            {#each archivedChats as chat (chat.id)}
              {@render chatRow(chat, true)}
            {/each}
          </ul>
        {/if}
      </div>
    {:else}
      {#if pinnedChats.length > 0}
        <div class="sb-section">
          <div class="sb-section-hdr">
            <span class="sb-section-label">Pinned</span>
          </div>
          <ul class="sb-list" role="list">
            {#each pinnedChats as chat (chat.id)}
              {@render chatRow(chat, false)}
            {/each}
          </ul>
        </div>
      {/if}

      <div class="sb-section">
        <div class="sb-section-hdr">
          <span class="sb-section-label">{pinnedChats.length > 0 ? 'Recent' : 'Chats'}</span>
          {#if archivedChats.length > 0}
            <button
              type="button"
              class="sb-filter-btn"
              onclick={() => (showArchived = true)}
              title="View archived chats"
            >
              Archived ({archivedChats.length})
            </button>
          {/if}
        </div>
        {#if recentChats.length === 0 && pinnedChats.length === 0}
          <div class="sb-empty">No chats yet</div>
        {:else if recentChats.length === 0}
          <div class="sb-empty">No other chats</div>
        {:else}
          <ul class="sb-list" role="list">
            {#each recentChats as chat (chat.id)}
              {@render chatRow(chat, false)}
            {/each}
          </ul>
        {/if}
      </div>
    {/if}
  </div>

  <div class="sb-footer">
    <button
      type="button"
      class="sb-settings-btn"
      onclick={() => (store.settingsOpen = true)}
      aria-label="Settings"
    >
      <Settings size={15} />
      <span>Settings</span>
      <span
        class="status-dot"
        class:online={store.anyProviderAvailable}
        title={store.anyProviderAvailable ? 'Provider connected' : 'Check provider setup'}
      ></span>
    </button>
  </div>
</aside>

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

  .sb-section-label {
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
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 7px;
  }

  .sb-item:hover {
    background: var(--sidebar-row-hover);
  }

  .sb-item.active {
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

  .sb-proj-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
    opacity: 0.85;
  }

  .sb-chat-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .sb-status-dot.responding {
    background: #22c55e;
    animation: sb-status-pulse 1.2s ease-in-out infinite;
  }

  .sb-status-dot.waiting {
    background: #f59e0b;
    animation: sb-status-pulse 1.2s ease-in-out infinite;
  }

  @keyframes sb-status-pulse {
    0%,
    100% {
      opacity: 0.35;
      transform: scale(0.85);
    }
    50% {
      opacity: 1;
      transform: scale(1.1);
    }
  }

  .sb-row-actions {
    display: none;
    align-items: center;
    gap: 2px;
    padding-right: 4px;
  }

  .sb-item:hover .sb-row-actions,
  .sb-item:has(:focus-visible) .sb-row-actions {
    display: flex;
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
    background: rgba(229, 72, 77, 0.18);
    color: var(--danger);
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

  .status-dot {
    margin-left: auto;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .status-dot.online {
    background: #22c55e;
  }
</style>
