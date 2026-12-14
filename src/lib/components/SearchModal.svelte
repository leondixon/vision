<script lang="ts">
  import { Search, MessageSquare, X } from 'lucide-svelte';
  import { api } from '../api';
  import { focusTrap } from '../focusTrap';
  import { store } from '../stores/app.svelte';
  import type { SearchResults } from '../types';

  let query = $state('');
  let results = $state<SearchResults>({ chats: [], messages: [] });
  let loading = $state(false);
  let activeIdx = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  interface FlatHit {
    key: string;
    chatId: string;
    title: string;
    subtitle: string;
    kind: 'chat' | 'message';
  }

  const hits = $derived.by((): FlatHit[] => {
    if (!query.trim()) {
      return store.chats
        .filter((c) => !c.archived)
        .slice(0, 12)
        .map((c) => ({
          key: `c-${c.id}`,
          chatId: c.id,
          title: c.title,
          subtitle: c.last_message_preview || 'Open chat',
          kind: 'chat'
        }));
    }
    const out: FlatHit[] = [];
    for (const c of results.chats) {
      out.push({
        key: `c-${c.id}`,
        chatId: c.id,
        title: c.title,
        subtitle: c.last_message_preview || 'Chat',
        kind: 'chat'
      });
    }
    for (const m of results.messages) {
      out.push({
        key: `m-${m.id}`,
        chatId: m.chat_id,
        title: m.chat_title,
        subtitle: m.snippet,
        kind: 'message'
      });
    }
    return out;
  });

  $effect(() => {
    requestAnimationFrame(() => inputEl?.focus());
  });

  $effect(() => {
    const q = query.trim();
    activeIdx = 0;
    if (timer) clearTimeout(timer);
    if (!q) {
      results = { chats: [], messages: [] };
      loading = false;
      return;
    }
    loading = true;
    timer = setTimeout(async () => {
      try {
        results = await api.search(q);
      } catch {
        results = { chats: [], messages: [] };
      } finally {
        loading = false;
      }
    }, 140);
  });

  function close() {
    store.searchOpen = false;
  }

  async function selectHit(hit: FlatHit) {
    close();
    await store.selectChat(hit.chatId);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (hits.length > 0) activeIdx = (activeIdx + 1) % hits.length;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (hits.length > 0) activeIdx = (activeIdx - 1 + hits.length) % hits.length;
    } else if (e.key === 'Enter' && hits[activeIdx]) {
      e.preventDefault();
      void selectHit(hits[activeIdx]);
    }
  }
  let pointerDownInside = false;

  function handleBackdropPointerDown(e: PointerEvent) {
    pointerDownInside = e.target !== e.currentTarget;
  }

  function handleBackdropClick(e: MouseEvent) {
    const wasInside = pointerDownInside;
    pointerDownInside = false;
    if (e.target === e.currentTarget && !wasInside) {
      close();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="search-backdrop"
  onpointerdown={handleBackdropPointerDown}
  onclick={handleBackdropClick}
>
  <div
    use:focusTrap
    class="search-card"
    role="dialog"
    aria-modal="true"
    aria-label="Search chats"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <div class="search-input-row">
      <Search size={16} class="search-ico" />
      <input
        bind:this={inputEl}
        type="text"
        bind:value={query}
        placeholder="Search chats and messages…"
        aria-label="Search chats and messages"
      />
      <button type="button" class="close-btn" onclick={close} aria-label="Close search">
        <X size={15} />
      </button>
    </div>

    <div class="search-results" role="listbox" aria-label="Search results">
      {#if loading}
        <div class="search-empty">Searching…</div>
      {:else if hits.length === 0}
        <div class="search-empty">
          {query.trim() ? 'No matching chats or messages' : 'No chats yet'}
        </div>
      {:else}
        {#each hits as hit, idx (hit.key)}
          <button
            type="button"
            class="hit-row"
            class:active={idx === activeIdx}
            role="option"
            aria-selected={idx === activeIdx}
            onmouseenter={() => (activeIdx = idx)}
            onclick={() => void selectHit(hit)}
          >
            <MessageSquare size={14} class="hit-ico" />
            <div class="hit-text">
              <div class="hit-title">{hit.title}</div>
              <div class="hit-sub">{hit.subtitle}</div>
            </div>
          </button>
        {/each}
      {/if}
    </div>
  </div>
</div>

<style>
  .search-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 12vh;
    z-index: 420;
    -webkit-app-region: no-drag;
  }

  .search-card {
    width: min(560px, calc(100vw - 32px));
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    overflow: hidden;
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.55);
  }

  .search-input-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .search-input-row :global(.search-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .search-input-row input {
    flex: 1;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 14.5px;
  }

  .close-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .search-results {
    max-height: 360px;
    overflow-y: auto;
    padding: 6px;
  }

  .search-empty {
    padding: 24px 12px;
    text-align: center;
    font-size: 13px;
    color: var(--text-muted);
  }

  .hit-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .hit-row.active {
    background: var(--bg-surface-hover);
  }

  .hit-row :global(.hit-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .hit-text {
    min-width: 0;
    flex: 1;
  }

  .hit-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hit-sub {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
