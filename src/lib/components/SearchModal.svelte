<script lang="ts">
  import { tick } from 'svelte';
  import {
    Search,
    MessageSquare,
    MessageSquareText,
    RotateCw,
    Archive,
    Command,
    Folder,
    GitBranch,
    Cpu,
    Clock
  } from 'lucide-svelte';
  import { api } from '../api';
  import { store } from '../stores/app.svelte';
  import { relativeTime } from '../stores/swarm.svelte';
  import Modal from './Modal.svelte';
  import type { Chat, SearchResults } from '../types';

  const DEBOUNCE_MS = 140;
  const RECENT_LIMIT = 12;
  const CHAT_TAB_LIMIT = 50;
  const LISTBOX_ID = 'search-listbox';
  const TABPANEL_ID = 'search-tabpanel';
  const HINT_ID = 'search-keyboard-hint';
  const WIDE_QUERY = '(min-width: 820px)';
  // Must match `.search-listbox` max-height so the height transition never animates through the clip.
  const LISTBOX_MAX_HEIGHT = 360;

  type Filter = 'all' | 'chats' | 'messages' | 'commands';

  const FILTERS: { id: Filter; label: string; placeholder: string }[] = [
    { id: 'all', label: 'All', placeholder: 'Search chats, messages and commands…' },
    { id: 'chats', label: 'Chats', placeholder: 'Search chats…' },
    { id: 'messages', label: 'Messages', placeholder: 'Search message history…' },
    { id: 'commands', label: 'Commands', placeholder: 'Search commands…' }
  ];

  /** Handled by App.svelte's `clankers:command` listener so shell-owned state stays in one place. */
  type ShellCommand =
    | 'new-chat'
    | 'settings'
    | 'toggle-sidebar'
    | 'toggle-panel'
    | 'toggle-theme'
    | 'view-team'
    | 'view-clanks'
    | 'stop-generation';

  interface PaletteCommand {
    id: string;
    title: string;
    description: string;
    shortcut?: string;
    keywords?: string;
    run: () => void;
  }

  interface Hit {
    key: string;
    optionId: string;
    kind: 'chat' | 'message' | 'command';
    title: string;
    subtitle: string;
    chatId?: string;
    /** From the hit itself, for search results whose chat isn't loaded in `store.chats`. */
    chatTitle?: string;
    projectId?: string | null;
    messageId?: string;
    archived?: boolean;
    command?: PaletteCommand;
    /** Chat last-message preview or message snippet, shown in the preview pane. */
    snippet?: string;
    time?: string;
    role?: string;
  }

  interface HitGroup {
    id: string;
    label: string;
    hits: Hit[];
  }

  interface Segment {
    text: string;
    match: boolean;
  }

  const isMac =
    typeof window !== 'undefined' &&
    (window.clankers?.platform
      ? window.clankers.platform === 'darwin'
      : /mac/i.test(navigator.platform));
  const nowMs = Date.now();

  let open = $state(true);
  let query = $state('');
  let filter = $state<Filter>('all');
  let results = $state<SearchResults>({ chats: [], messages: [] });
  let resultsQuery = $state('');
  let loading = $state(false);
  let error = $state<string | null>(null);
  let activeIdx = $state(0);
  let inputEl = $state<HTMLInputElement | null>(null);
  let listboxEl = $state<HTMLDivElement | null>(null);
  let listInnerEl = $state<HTMLDivElement | null>(null);
  let listHeight = $state<number | null>(null);
  let heightAnimated = $state(false);
  let wide = $state(typeof window !== 'undefined' && !!window.matchMedia?.(WIDE_QUERY).matches);
  let timer: ReturnType<typeof setTimeout> | null = null;
  let requestSeq = 0;

  function shortcut(key: string): string {
    return isMac ? `⌘${key}` : `Ctrl+${key}`;
  }

  function shell(command: ShellCommand): () => void {
    return () => window.dispatchEvent(new CustomEvent('clankers:command', { detail: { command } }));
  }

  const commands = $derived.by((): PaletteCommand[] => {
    const out: PaletteCommand[] = [
      {
        id: 'new-chat',
        title: 'New chat',
        description: 'Start a fresh conversation',
        shortcut: shortcut('N'),
        keywords: 'create start conversation',
        run: shell('new-chat')
      }
    ];
    for (const p of store.projects) {
      out.push({
        id: `new-chat-${p.id}`,
        title: `New chat in ${p.name}`,
        description: p.path || 'Start a conversation in this project',
        keywords: 'create start project repo',
        run: () => store.newChat(p.id)
      });
    }
    if (store.isActiveChatStreaming) {
      out.push({
        id: 'stop-generation',
        title: 'Stop generating',
        description: 'Interrupt the current response',
        shortcut: shortcut('.'),
        keywords: 'cancel abort interrupt',
        run: shell('stop-generation')
      });
    }
    out.push(
      {
        id: 'settings',
        title: 'Open settings',
        description: 'Preferences, agents and providers',
        shortcut: shortcut(','),
        keywords: 'preferences config options',
        run: shell('settings')
      },
      {
        id: 'integrations',
        title: 'Manage integrations',
        description: 'Connect Linear, Slack and other tools',
        keywords: 'settings linear slack connect',
        run: () => store.openSettings('integrations')
      },
      {
        id: 'toggle-sidebar',
        title: 'Toggle sidebar',
        description: 'Show or hide the chat list',
        shortcut: shortcut('B'),
        keywords: 'hide show chats list',
        run: shell('toggle-sidebar')
      },
      {
        id: 'toggle-panel',
        title: 'Toggle right panel',
        description: 'Show or hide the context drawer',
        shortcut: shortcut('\\'),
        keywords: 'drawer context hide show',
        run: shell('toggle-panel')
      },
      {
        id: 'toggle-theme',
        title: 'Switch theme',
        description: 'Toggle between light and dark',
        keywords: 'dark light appearance mode',
        run: shell('toggle-theme')
      },
      {
        id: 'view-team',
        title: 'View Team',
        description: 'Open the Team workspace',
        keywords: 'personas agents',
        run: shell('view-team')
      },
      {
        id: 'view-clanks',
        title: 'View Clanks',
        description: 'Open the Clank workspace',
        keywords: 'swarm board',
        run: shell('view-clanks')
      }
    );
    return out;
  });

  const chatById = $derived(new Map(store.chats.map((c) => [c.id, c])));

  function projectFor(projectId: string | null | undefined) {
    return projectId ? (store.projects.find((p) => p.id === projectId) ?? null) : null;
  }

  function joinParts(...parts: (string | null | undefined)[]): string {
    return parts.filter(Boolean).join(' · ');
  }

  function optionIdFor(key: string): string {
    return `search-opt-${key.replace(/[^\w-]/g, '_')}`;
  }

  function chatHit(
    id: string,
    title: string,
    projectId: string | null,
    preview: string,
    time: string,
    archived = false
  ): Hit {
    const key = `c-${id}`;
    return {
      key,
      optionId: optionIdFor(key),
      kind: 'chat',
      chatId: id,
      chatTitle: title,
      projectId,
      title,
      subtitle: joinParts(
        archived ? 'Archived' : null,
        projectFor(projectId)?.name ?? 'No project',
        relativeTime(time, nowMs)
      ),
      snippet: preview,
      time,
      archived
    };
  }

  function localChatHit(c: Chat): Hit {
    return chatHit(c.id, c.title, c.project_id, c.last_message_preview, c.last_message_at || c.updated_at, !!c.archived);
  }

  const trimmed = $derived(query.trim());

  const commandHits = $derived.by((): Hit[] => {
    const q = trimmed.toLowerCase();
    return commands
      .filter((c) => !q || `${c.title} ${c.description} ${c.keywords ?? ''}`.toLowerCase().includes(q))
      .map((c): Hit => {
        const key = `cmd-${c.id}`;
        return {
          key,
          optionId: optionIdFor(key),
          kind: 'command',
          title: c.title,
          subtitle: c.description,
          command: c
        };
      });
  });

  const searchedChats = $derived.by((): { live: Hit[]; archived: Hit[] } => {
    if (!trimmed) return { live: [], archived: [] };
    const live: Hit[] = [];
    const archived: Hit[] = [];
    for (const c of results.chats) {
      const local = chatById.get(c.id);
      const isArchived = !!local?.archived;
      const hit = chatHit(c.id, c.title, c.project_id, c.last_message_preview, c.updated_at, isArchived);
      (isArchived ? archived : live).push(hit);
    }
    // The backend may skip archived chats, so also match them locally by title.
    const q = trimmed.toLowerCase();
    const seen = new Set(archived.map((h) => h.chatId));
    for (const c of store.chats) {
      if (!c.archived || seen.has(c.id) || !c.title.toLowerCase().includes(q)) continue;
      archived.push(localChatHit(c));
    }
    return { live, archived };
  });

  const messageHits = $derived.by((): Hit[] =>
    trimmed
      ? results.messages.map((m): Hit => {
          const key = `m-${m.id}`;
          return {
            key,
            optionId: optionIdFor(key),
            kind: 'message',
            chatId: m.chat_id,
            chatTitle: m.chat_title,
            messageId: m.id,
            title: m.snippet,
            subtitle: joinParts(m.chat_title, relativeTime(m.created_at, nowMs)),
            snippet: m.snippet,
            time: m.created_at,
            role: m.role
          };
        })
      : []
  );

  const counts = $derived.by((): Record<Filter, number> | null => {
    if (!trimmed) return null;
    const chats = searchedChats.live.length + searchedChats.archived.length;
    const messages = messageHits.length;
    const cmds = commandHits.length;
    return { all: chats + messages + cmds, chats, messages, commands: cmds };
  });

  function recentChats(limit: number): Hit[] {
    return store.chats
      .filter((c) => !c.archived && !c.parent_chat_id)
      .slice(0, limit)
      .map(localChatHit);
  }

  const groups = $derived.by((): HitGroup[] => {
    const out: HitGroup[] = [];
    const push = (id: string, label: string, hits: Hit[]) => {
      if (hits.length) out.push({ id, label, hits });
    };
    if (filter === 'commands') {
      push('search-group-commands', 'Commands', commandHits);
      return out;
    }
    if (filter === 'messages') {
      push('search-group-messages', 'Messages', messageHits);
      return out;
    }
    if (filter === 'chats') {
      if (!trimmed) {
        push('search-group-recent', 'All chats', recentChats(CHAT_TAB_LIMIT));
        return out;
      }
      push('search-group-chats', 'Chats', searchedChats.live);
      push('search-group-archived', 'Archived chats', searchedChats.archived);
      return out;
    }
    if (!trimmed) {
      push('search-group-recent', 'Recent chats', recentChats(RECENT_LIMIT));
      push('search-group-commands', 'Commands', commandHits);
      return out;
    }
    push('search-group-chats', 'Chats', searchedChats.live);
    push('search-group-messages', 'Messages', messageHits);
    push('search-group-archived', 'Archived chats', searchedChats.archived);
    // After content hits so Enter on a typed chat title never fires a command by surprise.
    push('search-group-commands', 'Commands', commandHits);
    return out;
  });

  const hits = $derived(groups.flatMap((g) => g.hits));
  const activeHit = $derived(hits[Math.min(activeIdx, hits.length - 1)] ?? null);
  // Chats/messages highlight against the query that produced them, not one still in flight;
  // commands filter locally, so they always match the live query.
  const remoteQuery = $derived(trimmed ? resultsQuery : '');
  const filterMeta = $derived(FILTERS.find((f) => f.id === filter) ?? FILTERS[0]);
  // The Commands tab never shows backend search state.
  const remoteLoading = $derived(loading && filter !== 'commands');
  const remoteError = $derived(filter === 'commands' ? null : error);
  const showEmpty = $derived(!remoteError && !remoteLoading && hits.length === 0);
  const previewVisible = $derived(wide && activeHit !== null);

  const emptyText = $derived.by(() => {
    if (filter === 'messages' && !trimmed) return 'Type to search your message history';
    if (filter === 'commands') return 'No matching commands';
    if (!trimmed) return 'No chats yet';
    if (filter === 'chats') return 'No matching chats';
    if (filter === 'messages') return 'No matching messages';
    return 'No matching chats, messages or commands';
  });

  const statusText = $derived.by(() => {
    if (remoteError) return `Search failed. ${remoteError}`;
    if (remoteLoading) return 'Searching…';
    const scope = filter === 'all' ? '' : `${filterMeta.label}: `;
    if (!trimmed && filter === 'all') return '';
    if (hits.length === 0) return `${scope}${emptyText}`;
    return `${scope}${hits.length} result${hits.length === 1 ? '' : 's'}`;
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
      if (filter !== 'commands') activeIdx = 0;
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
    const mq = window.matchMedia?.(WIDE_QUERY);
    if (!mq) return;
    const sync = () => (wide = mq.matches);
    sync();
    mq.addEventListener('change', sync);
    return () => mq.removeEventListener('change', sync);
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
    // Command hits update synchronously, so the highlight must follow them now.
    activeIdx = 0;
    // Previous results stay rendered while the next request is pending.
    loading = true;
    timer = setTimeout(() => void runSearch(q), DEBOUNCE_MS);
    return () => {
      if (timer) clearTimeout(timer);
    };
  });

  // Observe the unclipped inner list: the listbox itself is height-locked, so its own size never changes.
  $effect(() => {
    const inner = listInnerEl;
    if (!inner || typeof ResizeObserver === 'undefined') return;
    const measure = () => (listHeight = Math.min(inner.offsetHeight, LISTBOX_MAX_HEIGHT));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(inner);
    // First measurement lands without a transition so the palette doesn't grow from zero on open.
    const raf = requestAnimationFrame(() => (heightAnimated = true));
    return () => {
      ro.disconnect();
      cancelAnimationFrame(raf);
    };
  });

  $effect(() => {
    const id = activeHit?.optionId;
    if (!id || !listboxEl) return;
    void tick().then(() => {
      listboxEl?.querySelector(`#${CSS.escape(id)}`)?.scrollIntoView({ block: 'nearest' });
    });
  });

  function setFilter(next: Filter) {
    if (filter === next) return;
    filter = next;
    activeIdx = 0;
  }

  function cycleFilter(step: 1 | -1) {
    const i = FILTERS.findIndex((f) => f.id === filter);
    setFilter(FILTERS[(i + step + FILTERS.length) % FILTERS.length].id);
  }

  function retry() {
    if (trimmed) void runSearch(trimmed);
    inputEl?.focus();
  }

  function close() {
    open = false;
  }

  async function selectHit(hit: Hit) {
    close();
    if (hit.kind === 'command') {
      hit.command?.run();
      return;
    }
    if (!hit.chatId) return;
    if (hit.kind === 'message' && hit.messageId) {
      await store.jumpToMessage(hit.chatId, hit.messageId);
      return;
    }
    await store.selectChat(hit.chatId);
  }

  function handleInputKeydown(e: KeyboardEvent) {
    const n = hits.length;
    if (e.key === 'Tab' && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey && !e.isComposing) {
      e.preventDefault();
      cycleFilter(1);
    } else if (e.key === 'ArrowDown') {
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

  function handleTabKeydown(e: KeyboardEvent) {
    const i = FILTERS.findIndex((f) => f.id === filter);
    let next: number;
    if (e.key === 'ArrowRight') next = (i + 1) % FILTERS.length;
    else if (e.key === 'ArrowLeft') next = (i - 1 + FILTERS.length) % FILTERS.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = FILTERS.length - 1;
    else return;
    e.preventDefault();
    const id = FILTERS[next].id;
    setFilter(id);
    document.getElementById(`search-tab-${id}`)?.focus();
  }

  function roleLabel(role: string | undefined): string {
    if (role === 'user') return 'You';
    if (role === 'assistant') return 'Assistant';
    return role ?? '';
  }
</script>

{#snippet highlighted(text: string, q: string)}
  {#each segments(text, q) as seg, i (i)}
    {#if seg.match}<mark>{seg.text}</mark>{:else}{seg.text}{/if}
  {/each}
{/snippet}

{#snippet preview(hit: Hit)}
  {#if hit.kind === 'command' && hit.command}
    <div class="preview-head">
      <Command size={15} class="preview-ico" aria-hidden="true" />
      <h3 class="preview-title">{hit.command.title}</h3>
    </div>
    <p class="preview-desc">{hit.command.description}</p>
    {#if hit.command.shortcut}
      <dl class="preview-meta text-terms">
        <dt>Shortcut</dt>
        <dd><kbd>{hit.command.shortcut}</kbd></dd>
      </dl>
    {/if}
    <p class="preview-foot">Press <kbd>↵</kbd> to run</p>
  {:else}
    {@const chat = hit.chatId ? chatById.get(hit.chatId) : undefined}
    {@const project = projectFor(chat?.project_id ?? hit.projectId)}
    <div class="preview-head">
      {#if hit.kind === 'message'}
        <MessageSquareText size={15} class="preview-ico" aria-hidden="true" />
      {:else if hit.archived}
        <Archive size={15} class="preview-ico" aria-hidden="true" />
      {:else}
        <MessageSquare size={15} class="preview-ico" aria-hidden="true" />
      {/if}
      <h3 class="preview-title">{chat?.title ?? hit.chatTitle ?? 'Chat'}</h3>
    </div>
    <dl class="preview-meta">
      <dt><Folder size={12} aria-hidden="true" /><span class="sr-only">Project</span></dt>
      <dd>
        {#if project}
          <span class="preview-dot" style:background={project.color} aria-hidden="true"></span>
          {project.name}
        {:else}
          No project
        {/if}
      </dd>
      {#if chat?.branch}
        <dt><GitBranch size={12} aria-hidden="true" /><span class="sr-only">Branch</span></dt>
        <dd>{chat.branch}</dd>
      {/if}
      {#if chat?.model}
        <dt><Cpu size={12} aria-hidden="true" /><span class="sr-only">Model</span></dt>
        <dd>{chat.model}</dd>
      {/if}
      {#if hit.time}
        <dt><Clock size={12} aria-hidden="true" /><span class="sr-only">Updated</span></dt>
        <dd>{relativeTime(hit.time, nowMs) || 'Unknown'}</dd>
      {/if}
    </dl>
    {#if hit.snippet}
      <div class="preview-snippet">
        <span class="preview-label">
          {hit.kind === 'message' ? roleLabel(hit.role) || 'Message' : 'Last message'}
        </span>
        <p>{@render highlighted(hit.snippet, remoteQuery)}</p>
      </div>
    {/if}
    {#if hit.archived}
      <p class="preview-foot">Archived · press <kbd>↵</kbd> to open</p>
    {/if}
  {/if}
{/snippet}

<Modal
  {open}
  onClose={close}
  onClosed={() => (store.searchOpen = false)}
  title="Search"
  maxWidth={previewVisible ? '740px' : '560px'}
  topAnchored={true}
>
  <div class="search-input-row">
    <Search size={16} class="search-ico" aria-hidden="true" />
    <input
      bind:this={inputEl}
      type="text"
      bind:value={query}
      placeholder={filterMeta.placeholder}
      aria-label={filterMeta.placeholder.replace('…', '')}
      aria-describedby={HINT_ID}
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

  <div class="search-tabs" role="tablist" aria-label="Filter results">
    {#each FILTERS as f (f.id)}
      <button
        type="button"
        id="search-tab-{f.id}"
        class="search-tab"
        class:active={filter === f.id}
        role="tab"
        aria-selected={filter === f.id}
        aria-controls={TABPANEL_ID}
        tabindex={filter === f.id ? 0 : -1}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => setFilter(f.id)}
        onkeydown={handleTabKeydown}
      >
        {f.label}
        {#if counts}
          <span class="search-tab-count">{counts[f.id]}</span>
        {/if}
      </button>
    {/each}
  </div>

  <div
    id={TABPANEL_ID}
    class="search-body"
    class:with-preview={previewVisible}
    role="tabpanel"
    aria-labelledby="search-tab-{filter}"
  >
    <div class="search-results" aria-busy={remoteLoading}>
      {#if remoteLoading}
        <div class="search-progress" aria-hidden="true"><span></span></div>
      {/if}

      {#if remoteError}
        <div class="search-error" role="alert">
          <div class="search-error-text">
            <strong>Search failed</strong>
            <span>{remoteError}</span>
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
        class:animated={heightAnimated}
        role="listbox"
        aria-label="Search results"
        bind:this={listboxEl}
        class:stale={remoteLoading && hits.length > 0}
        style:height={listHeight === null ? undefined : `${listHeight}px`}
      >
        <div class="search-listbox-inner" role="presentation" bind:this={listInnerEl}>
          {#each groups as group (group.id)}
            <div class="hit-group" role="group" aria-labelledby={group.id}>
              <div id={group.id} class="hit-group-label" role="presentation">{group.label}</div>
              {#each group.hits as hit (hit.key)}
                {@const idx = hits.indexOf(hit)}
                {@const q = hit.kind === 'command' ? trimmed : remoteQuery}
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
                    <div class="hit-title">{@render highlighted(hit.title, q)}</div>
                    <div class="hit-sub">{@render highlighted(hit.subtitle, q)}</div>
                  </div>
                  {#if hit.command?.shortcut}
                    <kbd class="hit-kbd" aria-label="Shortcut {hit.command.shortcut}">{hit.command.shortcut}</kbd>
                  {/if}
                </div>
              {/each}
            </div>
          {/each}
        </div>
      </div>

      {#if showEmpty}
        <div class="search-empty">{emptyText}</div>
      {/if}
    </div>

    {#if previewVisible && activeHit}
      <aside class="search-preview" aria-label="Preview">
        <div class="search-preview-inner">
          {@render preview(activeHit)}
        </div>
      </aside>
    {/if}
  </div>

  <p class="sr-only" aria-live="polite" aria-atomic="true">{statusText}</p>
  <p id={HINT_ID} class="sr-only">
    Use up and down arrows to move through results, Enter to open, Tab to change the filter, and
    Escape to close.
  </p>

  {#snippet footer()}
    <p class="search-hint" aria-hidden="true">
      <span><kbd>↑</kbd><kbd>↓</kbd> Navigate</span>
      <span class="sep">·</span>
      <span><kbd>↵</kbd> Open</span>
      <span class="sep">·</span>
      <span><kbd>Tab</kbd> Filter</span>
      <span class="sep">·</span>
      <span><kbd>Esc</kbd> Close</span>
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

  .search-tabs {
    display: flex;
    gap: 4px;
    margin-bottom: 10px;
  }

  .search-tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: 999px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .search-tab:hover {
    color: var(--text-primary);
    background: var(--bg-surface-hover);
  }

  .search-tab.active {
    color: var(--text-strong);
    background: var(--bg-surface);
    border-color: var(--border-medium);
  }

  .search-tab:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .search-tab-count {
    min-width: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-muted);
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .search-tab.active .search-tab-count {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .search-body {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }

  .search-body.with-preview {
    grid-template-columns: minmax(0, 1fr) 248px;
    gap: 12px;
    min-height: 196px;
  }

  .search-results {
    position: relative;
    min-width: 0;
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

  .search-listbox {
    max-height: 360px;
    overflow-y: auto;
    transition: opacity var(--dur-fast, 100ms) ease;
  }

  .search-listbox.animated {
    transition:
      height var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      opacity var(--dur-fast, 100ms) ease;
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
    /* Highlight follows the cursor/keys instantly, like Claude's palette. */
    transition: none;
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
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hit-row mark,
  .preview-snippet mark {
    background: var(--accent-soft);
    color: var(--accent-text);
    border-radius: 2px;
    padding: 0 1px;
  }

  kbd {
    display: inline-block;
    min-width: 16px;
    padding: 0 4px;
    border: 1px solid var(--border-medium);
    border-radius: 4px;
    font-family: var(--font-sans);
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
    color: var(--text-secondary);
  }

  .hit-kbd {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .search-preview {
    position: relative;
    min-width: 0;
    border-left: 1px solid var(--border-subtle);
  }

  /* Absolutely positioned so preview length never changes the palette height while arrowing. */
  .search-preview-inner {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    padding: 2px 2px 2px 14px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .preview-head {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .preview-head :global(.preview-ico) {
    flex-shrink: 0;
    margin-top: 2px;
    color: var(--text-muted);
  }

  .preview-title {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.35;
    color: var(--text-strong);
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .preview-desc {
    margin: 8px 0 0;
    line-height: 1.45;
  }

  .preview-meta {
    display: grid;
    grid-template-columns: 14px minmax(0, 1fr);
    gap: 5px 8px;
    align-items: center;
    margin: 10px 0 0;
  }

  .preview-meta.text-terms {
    grid-template-columns: auto minmax(0, 1fr);
  }

  .preview-meta dt {
    display: flex;
    color: var(--text-muted);
  }

  .preview-meta dd {
    margin: 0;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .preview-dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 4px;
    border-radius: 50%;
    vertical-align: 1px;
  }

  .preview-snippet {
    margin-top: 12px;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .preview-label {
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .preview-snippet p {
    margin: 4px 0 0;
    line-height: 1.5;
    color: var(--text-primary);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    display: -webkit-box;
    -webkit-line-clamp: 7;
    line-clamp: 7;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .preview-foot {
    margin: 12px 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .search-hint {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: 0 auto 0 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .search-hint kbd {
    margin-right: 2px;
  }

  .search-hint .sep {
    opacity: 0.6;
  }

  @media (prefers-reduced-motion: reduce) {
    .search-progress span {
      animation: none;
      left: 0;
      width: 100%;
      opacity: 0.6;
    }

    .search-listbox,
    .search-listbox.animated {
      transition: none;
    }
  }
</style>
