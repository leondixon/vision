<script lang="ts">
  import { MoreHorizontal, RotateCcw, Eraser, Trash2, Folder, Upload } from 'lucide-svelte';
  import ChatComposer from './ChatComposer.svelte';
  import MessageItem from './MessageItem.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import TypingDots from './TypingDots.svelte';
  import { formatModelLabel } from '../models';
  import { renderMarkdown, stripAcpActivityMarkers } from '../markdown';
  import { store } from '../stores/app.svelte';

  let scrollEl = $state<HTMLDivElement | null>(null);
  let composerRef = $state<ReturnType<typeof ChatComposer> | undefined>();
  let menuOpen = $state(false);
  let editingTitle = $state(false);
  let titleDraft = $state('');
  let dragOver = $state(false);
  let isNearBottom = $state(true);

  const chat = $derived(store.activeChat);
  const activeProject = $derived(store.activeProject);
  const isStreaming = $derived(store.isActiveChatStreaming);
  const streamHtml = $derived(
    store.streamingContent ? renderMarkdown(stripAcpActivityMarkers(store.streamingContent)) : ''
  );
  const lastAssistantId = $derived.by(() => {
    for (let i = store.messages.length - 1; i >= 0; i--) {
      if (store.messages[i].role === 'assistant') return store.messages[i].id;
    }
    return null;
  });

  $effect(() => {
    // Auto-scroll when messages or streaming content grow
    void store.messages.length;
    void store.streamingContent;
    if (isNearBottom && scrollEl) {
      requestAnimationFrame(() => {
        if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
      });
    }
  });

  function handleScroll() {
    if (!scrollEl) return;
    const dist = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
    isNearBottom = dist < 120;
  }

  function startTitleEdit() {
    if (!chat) return;
    titleDraft = chat.title;
    editingTitle = true;
  }

  async function saveTitle() {
    if (!chat) return;
    editingTitle = false;
    if (titleDraft.trim() && titleDraft.trim() !== chat.title) {
      await store.renameChat(chat.id, titleDraft.trim());
    }
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    const files = e.dataTransfer?.files;
    if (files && files.length > 0) {
      void composerRef?.addFiles(files);
    }
  }
</script>

<svelte:window onclick={() => (menuOpen = false)} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section
  class="chat-view"
  aria-label="Chat workspace"
  ondragover={(e) => {
    e.preventDefault();
    dragOver = true;
  }}
  ondragleave={(e) => {
    if (e.currentTarget === e.target) dragOver = false;
  }}
  ondrop={handleDrop}
>
  {#if dragOver}
    <div class="drop-overlay">
      <Upload size={26} />
      <span>Drop files or images to attach</span>
    </div>
  {/if}

  {#if !chat}
    <div class="empty-shell">
      <div class="empty-inner">
        <h1 class="empty-title">What would you like to work on?</h1>
        {#if activeProject}
          <div class="empty-repo-badge">
            <Folder size={13} />
            <span>{activeProject.name}</span>
          </div>
        {/if}
        <ChatComposer bind:this={composerRef} placeholder="Ask anything…" autofocus />
      </div>
    </div>
  {:else}
    <header class="chat-header">
      <div class="header-left">
        {#if editingTitle}
          <input
            class="title-input"
            bind:value={titleDraft}
            aria-label="Chat title"
            onblur={() => void saveTitle()}
            onkeydown={(e) => {
              if (e.key === 'Enter') void saveTitle();
              else if (e.key === 'Escape') editingTitle = false;
            }}
          />
        {:else}
          <button
            type="button"
            class="title-btn"
            onclick={startTitleEdit}
            title="Click to rename chat"
          >
            {chat.title}
          </button>
        {/if}

        {#if activeProject}
          <span class="header-repo" title={activeProject.path || activeProject.name}>
            <span class="repo-dot" style:background={activeProject.color}></span>
            {activeProject.name}
          </span>
        {/if}
      </div>

      <div class="header-right">
        <ModelPickerMenu compact />

        <div class="menu-anchor">
          <button
            type="button"
            class="icon-btn"
            aria-haspopup="menu"
            aria-expanded={menuOpen}
            aria-label="Chat options"
            onclick={(e) => {
              e.stopPropagation();
              menuOpen = !menuOpen;
            }}
          >
            <MoreHorizontal size={16} />
          </button>

          {#if menuOpen}
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <div
              class="hdr-menu"
              role="menu"
              tabindex="-1"
              onclick={(e) => e.stopPropagation()}
              onkeydown={(e) => {
                if (e.key === 'Escape') menuOpen = false;
              }}
            >
              <button
                type="button"
                class="hdr-menu-item"
                role="menuitem"
                onclick={() => {
                  menuOpen = false;
                  void store.resetChatContext(chat.id);
                }}
              >
                <RotateCcw size={13} />
                <span>Reset session context</span>
              </button>
              <button
                type="button"
                class="hdr-menu-item"
                role="menuitem"
                onclick={() => {
                  menuOpen = false;
                  void store.clearChat(chat.id);
                }}
              >
                <Eraser size={13} />
                <span>Clear messages</span>
              </button>
              <div class="hdr-sep"></div>
              <button
                type="button"
                class="hdr-menu-item danger"
                role="menuitem"
                onclick={() => {
                  menuOpen = false;
                  void store.deleteChat(chat.id);
                }}
              >
                <Trash2 size={13} />
                <span>Delete chat</span>
              </button>
            </div>
          {/if}
        </div>
      </div>
    </header>

    <div
      bind:this={scrollEl}
      class="messages-scroll"
      onscroll={handleScroll}
      aria-live="polite"
    >
      <div class="messages-inner">
        {#each store.messages as msg (msg.id)}
          <MessageItem message={msg} isLastAssistant={msg.id === lastAssistantId} />
        {/each}

        {#if isStreaming}
          <article class="streaming-row" aria-label="Assistant responding">
            <div class="streaming-meta">
              {formatModelLabel(store.activeModel, store.providerModels)}
            </div>
            {#if streamHtml}
              <div class="md-content streaming-content">{@html streamHtml}</div>
            {:else}
              <div class="streaming-dots"><TypingDots /></div>
            {/if}
          </article>
        {/if}
      </div>
    </div>

    <div class="composer-dock">
      <div class="composer-dock-inner">
        <ChatComposer bind:this={composerRef} placeholder="Reply…" />
      </div>
    </div>
  {/if}
</section>

<style>
  .chat-view {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    position: relative;
  }

  .drop-overlay {
    position: absolute;
    inset: 12px;
    border-radius: 12px;
    border: 2px dashed var(--accent-color);
    background: rgba(16, 16, 18, 0.82);
    color: var(--text-strong);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    font-size: 14px;
    font-weight: 500;
    z-index: 50;
    pointer-events: none;
  }

  .empty-shell {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .empty-inner {
    width: 100%;
    max-width: 680px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .empty-title {
    margin: 0;
    text-align: center;
    font-size: 24px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: -0.02em;
  }

  .empty-repo-badge {
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
  }

  .chat-header {
    height: 48px;
    padding: 0 16px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .header-left,
  .header-right {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .title-btn {
    border: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 600;
    padding: 4px 6px;
    border-radius: 6px;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 360px;
  }

  .title-btn:hover {
    background: var(--bg-surface-hover);
  }

  .title-input {
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 600;
    outline: none;
    width: 260px;
  }

  .header-repo {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    white-space: nowrap;
  }

  .repo-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .menu-anchor {
    position: relative;
  }

  .icon-btn {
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

  .icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .hdr-menu {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    min-width: 190px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
    z-index: 200;
  }

  .hdr-menu-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
  }

  .hdr-menu-item:hover {
    background: var(--bg-surface-hover);
  }

  .hdr-menu-item.danger {
    color: var(--danger);
  }

  .hdr-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px;
  }

  .messages-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 12px 20px 24px;
  }

  .messages-inner {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }

  .streaming-row {
    padding: 12px 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .streaming-meta {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .streaming-content {
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-primary);
  }

  .streaming-dots {
    padding: 6px 0;
  }

  .composer-dock {
    padding: 8px 20px 16px;
    flex-shrink: 0;
  }

  .composer-dock-inner {
    max-width: 760px;
    margin: 0 auto;
  }
</style>
