<script lang="ts">
  import {
    Plus,
    Search,
    Settings,
    MessageSquare,
    Pin,
    Trash2,
    Pencil,
    Folder,
    ChevronDown,
    ChevronRight
  } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { Chat } from '../types';

  let reposExpanded = $state(true);
  let renamingChatId = $state<string | null>(null);
  let renameDraft = $state('');

  const projectById = $derived(new Map(store.projects.map((p) => [p.id, p])));

  function startRename(chat: Chat, e: MouseEvent) {
    e.stopPropagation();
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
</script>

<aside class="sidebar" aria-label="Sidebar">
  <div class="sb-top">
    <div class="sb-brand">Clankers</div>
    <div class="sb-top-actions">
      <button
        type="button"
        class="sb-icon-btn"
        onclick={() => (store.searchOpen = true)}
        title="Search chats (Cmd+K)"
        aria-label="Search chats"
      >
        <Search size={15} />
      </button>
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
    </div>
  </div>

  <div class="sb-scroll">
    <div class="sb-section">
      <div class="sb-section-label">Chats</div>
      {#if store.chats.length === 0}
        <div class="sb-empty">No chats yet</div>
      {:else}
        <ul class="sb-list" role="list">
          {#each store.chats as chat (chat.id)}
            {@const proj = chat.project_id ? projectById.get(chat.project_id) : null}
            {@const active = store.activeChatId === chat.id}
            <li class="sb-item" class:active>
              {#if renamingChatId === chat.id}
                <input
                  class="sb-rename-input"
                  bind:value={renameDraft}
                  aria-label="Rename chat"
                  onblur={() => void commitRename(chat.id)}
                  onkeydown={(e) => {
                    if (e.key === 'Enter') void commitRename(chat.id);
                    else if (e.key === 'Escape') renamingChatId = null;
                  }}
                />
              {:else}
                <button
                  type="button"
                  class="sb-chat-btn"
                  aria-current={active ? 'page' : undefined}
                  onclick={() => void store.selectChat(chat.id)}
                >
                  <MessageSquare size={13} class="sb-chat-ico" />
                  <span class="sb-chat-title">{chat.title}</span>
                  {#if proj}
                    <span
                      class="sb-proj-dot"
                      style:background={proj.color}
                      title={proj.name}
                    ></span>
                  {/if}
                  {#if chat.pinned}
                    <Pin size={11} class="sb-pin-ico" />
                  {/if}
                </button>
                <div class="sb-row-actions">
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
                    class="sb-mini-btn danger"
                    title="Delete"
                    aria-label={`Delete ${chat.title}`}
                    onclick={(e) => {
                      e.stopPropagation();
                      void store.deleteChat(chat.id);
                    }}
                  >
                    <Trash2 size={12} />
                  </button>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </div>

    <div class="sb-section">
      <div class="sb-section-hdr">
        <button
          type="button"
          class="sb-collapse-btn"
          aria-expanded={reposExpanded}
          onclick={() => (reposExpanded = !reposExpanded)}
        >
          {#if reposExpanded}
            <ChevronDown size={12} />
          {:else}
            <ChevronRight size={12} />
          {/if}
          <span>Repos ({store.projects.length})</span>
        </button>
        <button
          type="button"
          class="sb-mini-btn"
          title="Add repo folder"
          aria-label="Add repo folder"
          onclick={() => store.openCreateProject()}
        >
          <Plus size={13} />
        </button>
      </div>

      {#if reposExpanded}
        {#if store.projects.length === 0}
          <div class="sb-empty">No repos added</div>
        {:else}
          <ul class="sb-list" role="list">
            {#each store.projects as proj (proj.id)}
              <li class="sb-item">
                <button
                  type="button"
                  class="sb-chat-btn"
                  title={proj.path || proj.name}
                  onclick={() => store.newChat(proj.id)}
                >
                  <span class="sb-proj-dot" style:background={proj.color}></span>
                  <Folder size={13} class="sb-chat-ico" />
                  <span class="sb-chat-title">{proj.name}</span>
                </button>
                <div class="sb-row-actions">
                  <button
                    type="button"
                    class="sb-mini-btn"
                    title="Edit repo"
                    aria-label={`Edit ${proj.name}`}
                    onclick={(e) => {
                      e.stopPropagation();
                      store.openEditProject(proj);
                    }}
                  >
                    <Pencil size={12} />
                  </button>
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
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
    flex-shrink: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-sidebar);
    padding: 12px 10px 10px;
    gap: 10px;
    user-select: none;
  }

  .sb-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 0 4px;
  }

  .sb-brand {
    font-size: 14px;
    font-weight: 700;
    color: var(--text-strong);
    letter-spacing: -0.02em;
  }

  .sb-top-actions {
    display: flex;
    align-items: center;
    gap: 4px;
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
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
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
    gap: 14px;
    padding-right: 2px;
  }

  .sb-section {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .sb-section-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 4px 8px 2px;
  }

  .sb-section-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px 4px;
  }

  .sb-collapse-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    cursor: pointer;
    padding: 2px 4px;
  }

  .sb-collapse-btn:hover {
    color: var(--text-secondary);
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
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }

  .sb-chat-btn :global(.sb-chat-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .sb-chat-btn :global(.sb-pin-ico) {
    color: var(--accent-color);
    flex-shrink: 0;
  }

  .sb-chat-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-proj-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .sb-row-actions {
    display: none;
    align-items: center;
    gap: 2px;
    padding-right: 4px;
  }

  .sb-item:hover .sb-row-actions,
  .sb-item:focus-within .sb-row-actions {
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

  .sb-rename-input {
    width: 100%;
    padding: 5px 8px;
    margin: 2px 4px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
    color: var(--text-primary);
    font-size: 13px;
    outline: none;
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
