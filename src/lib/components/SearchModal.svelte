<script lang="ts">
  import { tick } from 'svelte';
  import { Search, MessageSquare, MessageSquareText, RotateCw, Archive, Command } from 'lucide-svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import Modal from './Modal.svelte';
  import type { SearchResults } from '../types';

  const DEBOUNCE_MS = 140;
  const RECENT_LIMIT = 12;
  const LISTBOX_ID = 'search-listbox';

  let query = $state('');
  let results = $state<SearchResults>({ chats: [], messages: [] });
  let resultsQuery = $state('');
  let loading = $state(false);
  let error = $state<string | null>(null);
  let activeIdx = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);
  let listboxEl = $state<HTMLDivElement | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;
  let requestSeq = 0;

  /** Handled by App.svelte's `clankers:command` listener so shell-owned state stays in one place. */
  type PaletteCommand =
    | 'new-chat'
    | 'settings'
    | 'toggle-sidebar'
    | 'toggle-panel'
    | 'toggle-theme'
    | 'view-team'
    | 'view-clanks';

  interface Hit {
    key: string;
    optionId: string;
    chatId: string;
    title: string;
    subtitle: string;
    kind: 'chat' | 'message' | 'command';
    messageId?: string;
    command?: PaletteCommand;
    archived?: boolean;
  }

  const COMMANDS: { command: PaletteCommand; title: string; subtitle: string }[] = [
    { command: 'new-chat', title: 'New chat', subtitle: 'Start a fresh conversation' },
    { command: 'settings', title: 'Settings', subtitle: 'Open preferences' },
    { command: 'toggle-theme', title: 'Toggle theme', subtitle: 'Switch between light and dark' },
    { command: 'toggle-sidebar', title: 'Toggle sidebar', subtitle: 'Show or hide the chat list' },
    { command: 'toggle-panel', title: 'Toggle right panel', subtitle: 'Show or hide the context drawer' },
    { command: 'view-team', title: 'View Team', subtitle: 'Open the Team workspace' },
    { command: 'view-clanks', title: 'View Clanks', subtitle: 'Open the Clank workspace' }
  ];

  interface HitGroup {
    id: string;
    label: string;
    hits: Hit[];
  }

  interface Segment {
    text: string;
    match: boolean;
  }

  function optionIdFor(key: string): string {
    return `search-opt-${key.replace(/[^\w-]/g, '_')}`;
  }

  function makeHit(key: string, chatId: string, title: string, subtitle: string, kind: Hit['kind']): Hit {
    return { key, optionId: optionIdFor(key), chatId, title, subtitle, kind };
  }

  const trimmed = $derived(query.trim());

  const commandHits = $derived.by((): Hit[] => {
    const q = trimmed.toLowerCase();
    return COMMANDS.filter((c) => !q || c.title.toLowerCase().includes(q)).map((c) => ({
      ...makeHit(`cmd-${c.command}`, '', c.title, c.subtitle, 'command'),
      command: c.command
    }));
  });

  const groups = $derived.by((): HitGroup[] => {
    const out: HitGroup[] = [];
    if (!trimmed) {
      const recent = store.chats
        .filter((c) => !c.archived && !c.parent_chat_id)
        .slice(0, RECENT_LIMIT)
        .map((c) => makeHit(`c-${c.id}`, c.id, c.title, c.last_message_preview || 'Open chat', 'chat'));
      if (recent.length) out.push({ id: 'search-group-recent', label: 'Recent chats', hits: recent });
      if (commandHits.length) out.push({ id: 'search-group-commands', label: 'Commands', hits: commandHits });
      return out;
    }
    const archivedIds = new Set(store.chats.filter((c) => c.archived).map((c) => c.id));
    const chats: Hit[] = [];
    const archived: Hit[] = [];
    for (const c of results.chats) {
      const hit = makeHit(`c-${c.id}`, c.id, c.title, c.last_message_preview || 'Chat', 'chat');
      if (archivedIds.has(c.id)) archived.push({ ...hit, archived: true });
      else chats.push(hit);
    }
    // The backend may skip archived chats, so also match them locally by title.
    const q = trimmed.toLowerCase();
    const seen = new Set(archived.map((h) => h.chatId));
    for (const c of store.chats) {
      if (!c.archived || seen.has(c.id) || !c.title.toLowerCase().includes(q)) continue;
      archived.push({
        ...makeHit(`c-${c.id}`, c.id, c.title, c.last_message_preview || 'Archived chat', 'chat'),
        archived: true
      });
    }
    const messages = results.messages.map((m) => ({
      ...makeHit(`m-${m.id}`, m.chat_id, m.chat_title, m.snippet, 'message'),
      messageId: m.id
    }));
    if (chats.length) out.push({ id: 'search-group-chats', label: 'Chats', hits: chats });
    if (messages.length) out.push({ id: 'search-group-messages', label: 'Messages', hits: messages });
    if (archived.length) out.push({ id: 'search-group-archived', label: 'Archived chats', hits: archived });
    // After content hits so Enter on a typed chat title never fires a command by surprise.
    if (commandHits.length) out.push({ id: 'search-group-commands', label: 'Commands', hits: commandHits });
    return out;
  });

  const hits = $derived(groups.flatMap((g) => g.hits));
  const activeHit = $derived(hits[Math.min(activeIdx, hits.length - 1)] ?? null);
  // Highlight against the query that produced the visible results, not one still in flight.
  const highlightQuery = $derived(trimmed ? resultsQuery : '');
  const showEmpty = $derived(!error && !loading && hits.length === 0);

  const statusText = $derived.by(() => {
    if (error) return `Search failed. ${error}`;
    if (loading) return 'Searching…';
    if (!trimmed) return '';
    if (hits.length === 0) return 'No matching chats, messages or commands';
    return `${hits.length} result${hits.length === 1 ? '' : 's'}`;
  });

  function segments(text: string, q: string): Segment[] {
    if (!q || !text) return [{ text, match: false }];
    const haystack = text.toLowerCase();
    const needle = q.toLowerCase();
    const out: Segment[] = [];
    let from = 0;
    let idx = haystack.indexOf(needle, from);
    while (idx !== -1) {
      if (idx > from) out.push({ text: text.slice(from, idx), match: false });
      out.push({ text: text.slice(idx, idx + needle.length), match: true });
      from = idx + needle.length;
      idx = haystack.indexOf(needle, from);
    }
    if (from < text.length) out.push({ text: text.slice(from), match: false });
    return out;
  }

  async function runSearch(q: string) {
    const seq = ++requestSeq;
    loading = true;
    error = null;
    try {
      const next = await api.search(q);
      if (seq !== requestSeq) return;
      results = next;
      resultsQuery = q;
      activeIdx = 0;
    } catch (e) {
      if (seq !== requestSeq) return;
      error = e instanceof Error && e.message ? e.message : 'Something went wrong.';
    } finally {
      if (seq === requestSeq) loading = false;
    }
  }

  $effect(() => {
    requestAnimationFrame(() => inputEl?.focus());
  });

  $effect(() => {
    const q = trimmed;
    if (timer) clearTimeout(timer);
    if (!q) {
      requestSeq++;
      results = { chats: [], messages: [] };
      resultsQuery = '';
      loading = false;
      error = null;
      activeIdx = 0;
      return;
    }
    // Previous results stay rendered while the next request is pending.
    loading = true;
    timer = setTimeout(() => void runSearch(q), DEBOUNCE_MS);
    return () => {
      if (timer) clearTimeout(timer);
    };
  });

  $effect(() => {
    const id = activeHit?.optionId;
    if (!id || !listboxEl) return;
    void tick().then(() => {
      listboxEl?.querySelector(`#${CSS.escape(id)}`)?.scrollIntoView({ block: 'nearest' });
    });
  });

  function retry() {
    if (trimmed) void runSearch(trimmed);
    inputEl?.focus();
  }

  function close() {
    store.searchOpen = false;
  }

  async function selectHit(hit: Hit) {
    close();
    if (hit.kind === 'command' && hit.command) {
      window.dispatchEvent(
        new CustomEvent('clankers:command', { detail: { command: hit.command } })
      );
      return;
    }
    if (hit.kind === 'message' && hit.messageId) {
      await store.jumpToMessage(hit.chatId, hit.messageId);
      return;
    }
    await store.selectChat(hit.chatId);
  }

  function handleInputKeydown(e: KeyboardEvent) {
    const n = hits.length;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (n) activeIdx = (Math.min(activeIdx, n - 1) + 1) % n;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (n) activeIdx = (Math.min(activeIdx, n - 1) - 1 + n) % n;
    } else if (e.key === 'Home' && n && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      activeIdx = 0;
    } else if (e.key === 'End' && n && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      activeIdx = n - 1;
    } else if (e.key === 'Enter' && activeHit) {
      e.preventDefault();
      void selectHit(activeHit);
    }
  }
</script>

{#snippet highlighted(text: string)}
  {#each segments(text, highlightQuery) as seg, i (i)}
    {#if seg.match}<mark>{seg.text}</mark>{:else}{seg.text}{/if}
  {/each}
{/snippet}

<Modal open={true} onClose={close} title="Search" maxWidth="560px" topAnchored={true}>
  <div class="search-input-row">
    <Search size={16} class="search-ico" aria-hidden="true" />
    <input
      bind:this={inputEl}
      type="text"
      bind:value={query}
      placeholder="Search chats, messages and commands…"
      aria-label="Search chats, messages and commands"
      role="combobox"
      aria-autocomplete="list"
      aria-expanded={hits.length > 0}
      aria-controls={LISTBOX_ID}
      aria-activedescendant={activeHit?.optionId}
      autocomplete="off"
      spellcheck="false"
      onkeydown={handleInputKeydown}
    />
  </div>

  <div class="search-results" aria-busy={loading}>
    {#if loading}
      <div class="search-progress" aria-hidden="true"><span></span></div>
    {/if}

    {#if error}
      <div class="search-error" role="alert">
        <div class="search-error-text">
          <strong>Search failed</strong>
          <span>{error}</span>
        </div>
        <button type="button" class="btn btn-secondary" onclick={retry}>
          <RotateCw size={13} aria-hidden="true" />
          Retry
        </button>
      </div>
    {/if}

    <div
      id={LISTBOX_ID}
      class="search-listbox"
      role="listbox"
      aria-label="Search results"
      bind:this={listboxEl}
      class:stale={loading && hits.length > 0}
    >
      {#each groups as group (group.id)}
        <div class="hit-group" role="group" aria-labelledby={group.id}>
          <div id={group.id} class="hit-group-label" role="presentation">{group.label}</div>
          {#each group.hits as hit (hit.key)}
            {@const idx = hits.indexOf(hit)}
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              id={hit.optionId}
              class="hit-row"
              class:active={hit === activeHit}
              role="option"
              aria-selected={hit === activeHit}
              tabindex="-1"
              onmousemove={() => (activeIdx = idx)}
              onmousedown={(e) => e.preventDefault()}
              onclick={() => void selectHit(hit)}
            >
              {#if hit.kind === 'command'}
                <Command size={14} class="hit-ico" aria-hidden="true" />
              {:else if hit.archived}
                <Archive size={14} class="hit-ico" aria-hidden="true" />
              {:else if hit.kind === 'chat'}
                <MessageSquare size={14} class="hit-ico" aria-hidden="true" />
              {:else}
                <MessageSquareText size={14} class="hit-ico" aria-hidden="true" />
              {/if}
              <div class="hit-text">
                <div class="hit-title">{@render highlighted(hit.title)}</div>
                <div class="hit-sub">{@render highlighted(hit.subtitle)}</div>
              </div>
            </div>
          {/each}
        </div>
      {/each}
    </div>

    {#if showEmpty}
      <div class="search-empty">
        {trimmed ? 'No matching chats, messages or commands' : 'No chats yet'}
      </div>
    {/if}
  </div>

  <p class="sr-only" aria-live="polite" aria-atomic="true">{statusText}</p>

  {#snippet footer()}
    <p class="search-hint" aria-hidden="true">
      <kbd>↑</kbd><kbd>↓</kbd> navigate · <kbd>↵</kbd> open · <kbd>esc</kbd> close
    </p>
  {/snippet}
</Modal>

<style>
  .search-input-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    margin-bottom: 8px;
    border: 1px solid var(--border-medium);
    border-radius: var(--radius-md);
    background: var(--bg-surface);
  }

  .search-input-row:focus-within {
    border-color: var(--accent-border);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .search-input-row :global(.search-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .search-input-row input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 14.5px;
  }

  .search-results {
    position: relative;
  }

  .search-progress {
    position: absolute;
    top: -6px;
    left: 0;
    right: 0;
    height: 2px;
    overflow: hidden;
    border-radius: 1px;
    background: var(--accent-soft);
  }

  .search-progress span {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 35%;
    background: var(--accent-color);
    animation: search-progress 1s ease-in-out infinite;
  }

  @keyframes search-progress {
    from { left: -35%; }
    to { left: 100%; }
  }

  @media (prefers-reduced-motion: reduce) {
    .search-progress span {
      animation: none;
      left: 0;
      width: 100%;
      opacity: 0.6;
    }
  }

  .search-listbox {
    max-height: 360px;
    overflow-y: auto;
    transition: opacity var(--motion-fast) ease;
  }

  .search-listbox.stale {
    opacity: 0.6;
  }

  .hit-group + .hit-group {
    margin-top: 6px;
  }

  .hit-group-label {
    padding: 6px 10px 4px;
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .search-empty {
    padding: 24px 12px;
    text-align: center;
    font-size: 13px;
    color: var(--text-muted);
  }

  .search-error {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    margin-bottom: 6px;
    border: 1px solid var(--danger-border);
    border-radius: var(--radius-md);
    background: var(--danger-soft);
    font-size: 12.5px;
  }

  .search-error-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    color: var(--text-secondary);
  }

  .search-error-text strong {
    color: var(--danger);
    font-weight: 600;
  }

  .hit-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: var(--radius-md);
    color: var(--text-primary);
    cursor: pointer;
  }

  .hit-row.active {
    background: var(--bg-surface-hover);
    box-shadow: inset 2px 0 0 var(--accent-color);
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

  .hit-row mark {
    background: var(--accent-soft);
    color: var(--accent-text);
    border-radius: 2px;
    padding: 0 1px;
  }

  .search-hint {
    margin: 0 auto 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .search-hint kbd {
    display: inline-block;
    min-width: 16px;
    padding: 0 4px;
    margin-right: 2px;
    border: 1px solid var(--border-medium);
    border-radius: 4px;
    font-family: var(--font-sans);
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
    color: var(--text-secondary);
  }
</style>
