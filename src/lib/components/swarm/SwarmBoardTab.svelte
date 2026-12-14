<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import { swarmStore } from '../../stores/swarm.svelte';
  import type { SwarmBoardMessage, SwarmChannel } from '../../swarmTypes';

  interface Props {
    onSelectMember?: (name: string) => void;
  }
  let { onSelectMember }: Props = $props();

  // ---------------------------------------------------------------------------
  // Token rendering (safe: text is only ever emitted as text nodes, never {@html})
  // ---------------------------------------------------------------------------

  type Segment =
    | { k: 'text'; v: string }
    | { k: 'code'; v: string }
    | { k: 'mention'; v: string; name: string }
    | { k: 'seq'; v: string; seq: number }
    | { k: 'chan'; v: string; name: string };

  const TOKEN_RE = /`([^`\n]+)`|@([A-Za-z0-9][A-Za-z0-9_-]*)|#(\d+)(?![\w-])|#([a-z][a-z0-9_-]*)/g;

  function tokenize(text: string): Segment[] {
    const out: Segment[] = [];
    let last = 0;
    for (const m of text.matchAll(TOKEN_RE)) {
      const i = m.index ?? 0;
      const prev = i > 0 ? text[i - 1] : '';
      // Skip email-like / path-like matches (e.g. `a@b.com`, `foo#bar`).
      if (m[1] === undefined && prev && /[\w@#./]/.test(prev)) continue;
      if (i > last) out.push({ k: 'text', v: text.slice(last, i) });
      if (m[1] !== undefined) out.push({ k: 'code', v: m[1] });
      else if (m[2] !== undefined) out.push({ k: 'mention', v: m[0], name: m[2] });
      else if (m[3] !== undefined) out.push({ k: 'seq', v: m[0], seq: Number(m[3]) });
      else if (m[4] !== undefined) out.push({ k: 'chan', v: m[0], name: m[4] });
      last = i + m[0].length;
    }
    if (last < text.length) out.push({ k: 'text', v: text.slice(last) });
    return out;
  }

  // ---------------------------------------------------------------------------
  // Derived data
  // ---------------------------------------------------------------------------

  let query = $state('');
  let draft = $state('');
  let sending = $state(false);
  let flashSeq = $state<number | null>(null);
  let now = $state(Date.now());

  const snapshot = $derived(swarmStore.snapshot);
  const board = $derived(snapshot?.board ?? []);
  const members = $derived(snapshot?.members ?? []);
  const selectedChannel = $derived(swarmStore.selectedChannel);
  const isStopped = $derived((snapshot?.meta.status ?? swarmStore.activeSwarmMeta?.status) === 'stopped');

  const channels = $derived.by<SwarmChannel[]>(() => {
    const list = [...(snapshot?.channels ?? [])];
    if (!list.some((c) => c.name === 'main')) {
      list.unshift({
        name: 'main',
        topic: '',
        created_by: 'coordinator',
        archived: false,
        subscribers: [],
        created_at: ''
      });
    }
    return list.sort((a, b) => {
      if (a.name === 'main') return -1;
      if (b.name === 'main') return 1;
      if (a.archived !== b.archived) return a.archived ? 1 : -1;
      return a.name.localeCompare(b.name);
    });
  });
  const channelNames = $derived(new Set(channels.map((c) => c.name)));

  const channelCounts = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const m of board) counts.set(m.channel, (counts.get(m.channel) ?? 0) + 1);
    return counts;
  });

  const knownNames = $derived(new Set(['coordinator', ...members.map((m) => m.name)]));
  const activeMembers = $derived(members.filter((m) => m.state !== 'killed'));
  const boardSeqs = $derived(new Set(board.map((m) => m.seq)));

  const filtered = $derived.by<SwarmBoardMessage[]>(() => {
    const base = swarmStore.boardMessages;
    const q = query.trim().toLowerCase();
    if (!q) return base;
    const seqQuery = /^#?\d+$/.test(q) ? Number(q.replace('#', '')) : null;
    return base.filter((m) => {
      if (seqQuery !== null && m.seq === seqQuery) return true;
      const author = m.author.toLowerCase();
      return (
        m.text.toLowerCase().includes(q) ||
        author.includes(q.replace(/^@/, '')) ||
        `#${m.seq}` === q ||
        `#${m.channel}`.includes(q)
      );
    });
  });

  const tokenCache = $derived(new Map(filtered.map((m) => [m.seq, tokenize(m.text)])));

  // ---------------------------------------------------------------------------
  // Feed scrolling
  // ---------------------------------------------------------------------------

  let feedEl = $state<HTMLDivElement | null>(null);
  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  let nearBottom = $state(true);
  let unseen = $state(0);
  let lastSeenSeq = 0;
  let lastViewKey = '';
  let jumpInFlight = false;
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  let clockTimer: ReturnType<typeof setInterval> | null = null;

  const NEAR_BOTTOM_PX = 80;

  function prefersReducedMotion(): boolean {
    return typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
  }

  function onFeedScroll() {
    if (!feedEl) return;
    const dist = feedEl.scrollHeight - feedEl.scrollTop - feedEl.clientHeight;
    nearBottom = dist < NEAR_BOTTOM_PX;
    if (nearBottom) unseen = 0;
  }

  function scrollToBottom(smooth = false) {
    if (!feedEl) return;
    feedEl.scrollTo({
      top: feedEl.scrollHeight,
      behavior: smooth && !prefersReducedMotion() ? 'smooth' : 'auto'
    });
    unseen = 0;
    nearBottom = true;
  }

  // React to new messages / view changes.
  $effect(() => {
    const list = filtered;
    const newest = list.length ? list[list.length - 1].seq : 0;
    const viewKey = `${swarmStore.selectedSwarmId}|${selectedChannel}|${query}`;
    untrack(() => {
      const viewChanged = viewKey !== lastViewKey;
      lastViewKey = viewKey;
      if (viewChanged) {
        lastSeenSeq = newest;
        unseen = 0;
        // A #seq jump positions the feed itself; don't yank it to the bottom.
        if (!jumpInFlight) void tick().then(() => scrollToBottom(false));
        return;
      }
      if (newest > lastSeenSeq) {
        const added = list.filter((m) => m.seq > lastSeenSeq).length;
        const firstLoad = lastSeenSeq === 0;
        lastSeenSeq = newest;
        if (nearBottom || firstLoad) {
          void tick().then(() => scrollToBottom(!firstLoad));
        } else {
          unseen += added;
        }
      }
    });
  });

  async function jumpToSeq(seq: number) {
    if (!boardSeqs.has(seq)) return;
    if (!filtered.some((m) => m.seq === seq)) {
      jumpInFlight = true;
      try {
        query = '';
        swarmStore.setSelectedChannel('all');
        await tick();
        await tick();
      } finally {
        jumpInFlight = false;
      }
    }
    const el = document.getElementById(`swarm-msg-${seq}`);
    if (!el) return;
    el.scrollIntoView({ behavior: prefersReducedMotion() ? 'auto' : 'smooth', block: 'center' });
    el.focus({ preventScroll: true });
    flashSeq = seq;
    if (flashTimer) clearTimeout(flashTimer);
    flashTimer = setTimeout(() => {
      flashSeq = null;
      flashTimer = null;
    }, 1800);
  }

  function selectMember(name: string) {
    onSelectMember?.(name);
  }

  function selectChannel(name: string) {
    swarmStore.setSelectedChannel(name);
  }

  // ---------------------------------------------------------------------------
  // Composer
  // ---------------------------------------------------------------------------

  const targetChannel = $derived(selectedChannel === 'all' ? 'main' : selectedChannel);
  const canSend = $derived(!isStopped && !sending && draft.trim().length > 0 && !!swarmStore.selectedSwarmId);

  function autosize() {
    if (!textareaEl) return;
    textareaEl.style.height = 'auto';
    textareaEl.style.height = `${Math.min(textareaEl.scrollHeight, 140)}px`;
  }

  async function insertToken(token: string) {
    const needsSpace = draft.length > 0 && !/\s$/.test(draft);
    draft = `${draft}${needsSpace ? ' ' : ''}${token} `;
    await tick();
    autosize();
    if (textareaEl) {
      textareaEl.focus();
      textareaEl.setSelectionRange(draft.length, draft.length);
    }
  }

  async function send() {
    if (!canSend) return;
    const text = draft;
    sending = true;
    try {
      const ok = await swarmStore.postMessage(text, targetChannel, 'coordinator');
      if (ok) {
        draft = '';
        await tick();
        autosize();
        nearBottom = true;
      }
    } finally {
      sending = false;
      await tick();
      textareaEl?.focus();
    }
  }

  function onComposerKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void send();
    }
  }

  async function copyPath(path: string) {
    try {
      await navigator.clipboard.writeText(path);
    } catch {
      /* clipboard unavailable — path is still visible/selectable */
    }
  }

  // ---------------------------------------------------------------------------
  // Formatting
  // ---------------------------------------------------------------------------

  function shortTime(iso: string, nowMs: number): string {
    const t = Date.parse(iso);
    if (Number.isNaN(t)) return '';
    const secs = Math.max(0, (nowMs - t) / 1000);
    if (secs < 45) return 'now';
    if (secs < 3600) return `${Math.round(secs / 60)}m`;
    if (secs < 86400) return `${Math.floor(secs / 3600)}h`;
    return new Date(t).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  }

  function fullTime(iso: string): string {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? '' : new Date(t).toLocaleString();
  }

  onMount(() => {
    clockTimer = setInterval(() => (now = Date.now()), 30_000);
  });

  onDestroy(() => {
    if (flashTimer) clearTimeout(flashTimer);
    if (clockTimer) clearInterval(clockTimer);
  });
</script>

<div class="board-tab">
  <!-- Channel bar -->
  <div class="channel-bar">
    <div class="channel-pills" role="group" aria-label="Board channels">
      <button
        type="button"
        class="chan-pill"
        class:active={selectedChannel === 'all'}
        aria-pressed={selectedChannel === 'all'}
        onclick={() => selectChannel('all')}
      >
        All
        <span class="chan-count" aria-hidden="true">{board.length}</span>
      </button>
      {#each channels as ch (ch.name)}
        <button
          type="button"
          class="chan-pill"
          class:active={selectedChannel === ch.name}
          class:archived={ch.archived}
          aria-pressed={selectedChannel === ch.name}
          aria-label={`#${ch.name}${ch.archived ? ' (archived)' : ''}, ${channelCounts.get(ch.name) ?? 0} messages`}
          title={ch.topic || (ch.archived ? 'Archived channel' : `#${ch.name}`)}
          onclick={() => selectChannel(ch.name)}
        >
          #{ch.name}
          {#if (channelCounts.get(ch.name) ?? 0) > 0}
            <span class="chan-count" aria-hidden="true">{channelCounts.get(ch.name)}</span>
          {/if}
        </button>
      {/each}
    </div>
    <div class="search-wrap">
      <svg class="search-icon" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" aria-hidden="true">
        <circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" />
      </svg>
      <input
        type="search"
        class="search-input"
        placeholder="Filter text, @author, #seq"
        aria-label="Filter board messages"
        bind:value={query}
        onkeydown={(e) => {
          if (e.key === 'Escape' && query) {
            e.preventDefault();
            query = '';
          }
        }}
      />
    </div>
  </div>

  <!-- Feed -->
  <div class="feed-wrap">
    <!-- Scrollable log must be keyboard-focusable so it can be scrolled without a mouse (WCAG 2.1.1). -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="feed"
      bind:this={feedEl}
      onscroll={onFeedScroll}
      role="log"
      aria-live="polite"
      aria-relevant="additions"
      aria-label="Clank board messages"
      tabindex="0"
    >
      {#if !snapshot}
        <div class="empty-state">
          <p class="empty-title">{swarmStore.loadingSnapshot ? 'Loading board…' : 'No clank selected'}</p>
        </div>
      {:else if filtered.length === 0}
        <div class="empty-state">
          {#if board.length === 0}
            <p class="empty-title">The board is empty</p>
            <p class="empty-sub">Posts from the coordinator and clankers will appear here live.</p>
          {:else if query.trim()}
            <p class="empty-title">No messages match “{query.trim()}”</p>
            <button type="button" class="link-btn" onclick={() => (query = '')}>Clear filter</button>
          {:else}
            <p class="empty-title">No messages in #{selectedChannel} yet</p>
            <button type="button" class="link-btn" onclick={() => selectChannel('all')}>Show all channels</button>
          {/if}
        </div>
      {:else}
        {#each filtered as msg (msg.seq)}
          <article
            id={`swarm-msg-${msg.seq}`}
            class="msg"
            class:flash={flashSeq === msg.seq}
            class:is-done={msg.is_done}
            class:is-stall={msg.is_stall}
            class:from-coordinator={msg.author === 'coordinator'}
            aria-label={`Message #${msg.seq} from @${msg.author}`}
            tabindex="-1"
          >
            <header class="msg-hdr">
              <button
                type="button"
                class="seq-badge"
                title={`Reference #${msg.seq} in your message`}
                aria-label={`Reference message #${msg.seq} in composer`}
                onclick={() => insertToken(`#${msg.seq}`)}
                disabled={isStopped}
              >#{msg.seq}</button>
              <button
                type="button"
                class="author-pill"
                aria-label={`Show member @${msg.author}`}
                onclick={() => selectMember(msg.author)}
              >@{msg.author}</button>
              {#if selectedChannel === 'all'}
                <button
                  type="button"
                  class="chan-chip"
                  aria-label={`Show channel #${msg.channel}`}
                  onclick={() => selectChannel(msg.channel)}
                >#{msg.channel}</button>
              {/if}
              {#if msg.is_done}
                <span class="status-chip done">[done]</span>
              {/if}
              {#if msg.is_stall}
                <span class="status-chip stall">[stall]</span>
              {/if}
              <time class="msg-time" datetime={msg.created_at} title={fullTime(msg.created_at)}>
                {shortTime(msg.created_at, now)}
              </time>
            </header>

            <!-- prettier-ignore -->
            <div class="msg-body">{#each tokenCache.get(msg.seq) ?? [] as seg, i (i)}{#if seg.k === 'text'}{seg.v}{:else if seg.k === 'code'}<code class="tok-code">{seg.v}</code>{:else if seg.k === 'mention'}{#if knownNames.has(seg.name)}<button
                      type="button"
                      class="tok tok-mention"
                      aria-label={`Show member @${seg.name}`}
                      onclick={() => selectMember(seg.name)}>{seg.v}</button
                    >{:else}<span class="tok tok-mention static">{seg.v}</span>{/if}{:else if seg.k === 'seq'}{#if boardSeqs.has(seg.seq)}<button
                      type="button"
                      class="tok tok-seq"
                      aria-label={`Jump to message #${seg.seq}`}
                      onclick={() => jumpToSeq(seg.seq)}>{seg.v}</button
                    >{:else}<span class="tok tok-seq static">{seg.v}</span>{/if}{:else if seg.k === 'chan'}{#if channelNames.has(seg.name)}<button
                      type="button"
                      class="tok tok-chan"
                      aria-label={`Show channel #${seg.name}`}
                      onclick={() => selectChannel(seg.name)}>{seg.v}</button
                    >{:else}{seg.v}{/if}{/if}{/each}</div>

            {#if msg.screenshots?.length > 0}
              <ul class="shots" aria-label="Screenshots">
                {#each msg.screenshots as shot, si (si)}
                  <li class="shot-card">
                    <span class="shot-icon" aria-hidden="true">
                      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                        <rect x="3" y="4" width="18" height="16" rx="2" /><circle cx="9" cy="10" r="2" /><path d="m21 16-5-5-9 9" />
                      </svg>
                    </span>
                    <span class="shot-text">
                      <span class="shot-caption">{shot.caption?.trim() || 'Screenshot'}</span>
                      <span class="shot-path selectable" title={shot.path}>{shot.path || 'Path unavailable'}</span>
                    </span>
                    {#if shot.path}
                      <button
                        type="button"
                        class="mini-btn"
                        aria-label={`Copy screenshot path ${shot.path}`}
                        onclick={() => copyPath(shot.path)}
                      >Copy</button>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </article>
        {/each}
      {/if}
    </div>

    {#if unseen > 0 && !nearBottom}
      <button
        type="button"
        class="jump-latest"
        aria-label={`Jump to latest messages, ${unseen} new`}
        onclick={() => scrollToBottom(true)}
      >
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M12 5v14M5 12l7 7 7-7" />
        </svg>
        {unseen} new · Jump to latest
      </button>
    {/if}
  </div>

  <!-- Composer -->
  <form
    class="composer"
    aria-label="Board composer"
    onsubmit={(e) => {
      e.preventDefault();
      void send();
    }}
  >
    {#if activeMembers.length > 0 && !isStopped}
      <div class="mention-row" role="group" aria-label="Quick mentions">
        {#each activeMembers as m (m.name)}
          <button
            type="button"
            class="mention-chip"
            aria-label={`Mention @${m.name}`}
            onclick={() => insertToken(`@${m.name}`)}
          >
            <span class={`chip-dot st-${m.state}`} aria-hidden="true"></span>@{m.name}
          </button>
        {/each}
      </div>
    {/if}

    {#if swarmStore.actionError}
      <p class="composer-error" role="alert">{swarmStore.actionError}</p>
    {/if}

    <div class="composer-box" class:disabled={isStopped}>
      <textarea
        bind:this={textareaEl}
        bind:value={draft}
        class="composer-input"
        rows="1"
        aria-label="Post to clank board"
        placeholder={isStopped ? 'Clank is stopped' : `Message #${targetChannel} as @coordinator`}
        disabled={isStopped}
        oninput={autosize}
        onkeydown={onComposerKeydown}
      ></textarea>
      <button type="submit" class="send-btn" aria-label="Send message" disabled={!canSend}>
        {#if sending}
          <span class="spinner" aria-hidden="true"></span>
        {:else}
          <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M12 19V5M5 12l7-7 7 7" />
          </svg>
        {/if}
      </button>
    </div>
    <p class="composer-hint" aria-hidden="true">
      <kbd>Enter</kbd> to send · <kbd>Shift</kbd>+<kbd>Enter</kbd> newline · posting to #{targetChannel}
    </p>
  </form>
</div>

<style>
  .board-tab {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    font-family: var(--font-sans);
    color: var(--text-primary);
  }

  /* ---- Channel bar ---- */
  .channel-bar {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 10px 12px 8px;
    border-bottom: 1px solid var(--border-subtle);
    flex-shrink: 0;
  }

  .channel-pills {
    display: flex;
    gap: 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .channel-pills::-webkit-scrollbar {
    display: none;
  }

  .chan-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .chan-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .chan-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .chan-pill.archived {
    opacity: 0.5;
  }

  .chan-pill.archived.active {
    opacity: 0.8;
  }

  .chan-count {
    font-size: 10px;
    font-weight: 600;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .chan-pill.active .chan-count {
    background: var(--accent-border);
    color: var(--accent-color);
  }

  .search-wrap {
    position: relative;
    display: flex;
    align-items: center;
  }

  .search-icon {
    position: absolute;
    left: 9px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .search-input {
    width: 100%;
    height: 28px;
    padding: 0 9px 0 27px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 12px;
    font-family: inherit;
    outline: none;
  }

  .search-input::placeholder {
    color: var(--text-muted);
  }

  .search-input:focus {
    border-color: var(--accent-border);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  /* ---- Feed ---- */
  .feed-wrap {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .feed {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    outline: none;
  }

  .feed:focus-visible {
    box-shadow: inset 0 0 0 2px var(--accent-border);
  }

  .empty-state {
    margin: auto 0;
    padding: 28px 12px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }

  .empty-title {
    margin: 0;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .empty-sub {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-muted);
    max-width: 240px;
  }

  .link-btn {
    border: none;
    background: transparent;
    color: var(--accent-color);
    font-size: 12px;
    cursor: pointer;
    padding: 2px 4px;
    border-radius: 4px;
  }

  .link-btn:hover {
    text-decoration: underline;
  }

  .msg {
    position: relative;
    padding: 8px 10px 9px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--glass-card-bg);
    transition: background-color 200ms ease, border-color 200ms ease, box-shadow 200ms ease;
    scroll-margin: 12px;
    outline: none;
  }

  .msg:hover {
    background: var(--glass-card-hover);
  }

  .msg.from-coordinator {
    border-color: var(--accent-border);
    background: color-mix(in srgb, var(--accent-soft) 45%, transparent);
  }

  .msg.is-done {
    box-shadow: inset 2px 0 0 #10b981;
  }

  .msg.is-stall {
    box-shadow: inset 2px 0 0 #f59e0b;
  }

  .msg:focus-visible {
    border-color: var(--accent-color);
  }

  .msg.flash {
    animation: msg-flash 1.8s ease;
  }

  @keyframes msg-flash {
    0%,
    35% {
      background: var(--accent-soft);
      border-color: var(--accent-color);
      box-shadow: 0 0 0 2px var(--accent-border);
    }
    100% {
      box-shadow: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .msg.flash {
      animation: none;
      border-color: var(--accent-color);
      background: var(--accent-soft);
    }
  }

  .msg-hdr {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    margin-bottom: 4px;
    min-width: 0;
  }

  .seq-badge,
  .author-pill,
  .chan-chip {
    display: inline-flex;
    align-items: center;
    border: none;
    cursor: pointer;
    font-family: inherit;
    white-space: nowrap;
  }

  .seq-badge {
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--bg-surface-active);
    color: var(--text-muted);
    font-family: var(--font-mono);
    font-size: 10.5px;
  }

  .seq-badge:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .seq-badge:disabled {
    cursor: default;
  }

  .author-pill {
    padding: 1px 6px;
    border-radius: 999px;
    background: transparent;
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 600;
  }

  .author-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--accent-color);
  }

  .chan-chip {
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--sidebar-slot-bg);
    color: var(--text-secondary);
    font-size: 10.5px;
  }

  .chan-chip:hover {
    color: var(--text-primary);
  }

  .status-chip {
    padding: 0 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    font-family: var(--font-mono);
    line-height: 16px;
  }

  .status-chip.done {
    background: rgba(16, 185, 129, 0.15);
    color: #34d399;
    border: 1px solid rgba(16, 185, 129, 0.35);
  }

  .status-chip.stall {
    background: rgba(245, 158, 11, 0.15);
    color: #fbbf24;
    border: 1px solid rgba(245, 158, 11, 0.38);
  }

  :global(:root[data-theme='light']) .status-chip.done {
    color: #047857;
  }

  :global(:root[data-theme='light']) .status-chip.stall {
    color: #b45309;
  }

  .msg-time {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .msg-body {
    font-size: 12.5px;
    line-height: 1.55;
    color: var(--text-primary);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    word-break: break-word;
    user-select: text;
    -webkit-user-select: text;
  }

  .tok {
    display: inline;
    padding: 0 3px;
    margin: 0;
    border: none;
    border-radius: 4px;
    font: inherit;
    line-height: inherit;
  }

  button.tok {
    cursor: pointer;
  }

  .tok-mention {
    background: var(--accent-soft);
    color: var(--accent-color);
    font-weight: 500;
  }

  .tok-mention.static {
    background: var(--sidebar-slot-bg);
    color: var(--text-secondary);
  }

  .tok-seq {
    background: var(--skill-blue-bg);
    color: var(--skill-blue);
    font-family: var(--font-mono);
    font-size: 0.92em;
  }

  .tok-seq.static {
    background: transparent;
    color: var(--text-secondary);
  }

  .tok-chan {
    background: transparent;
    color: var(--skill-blue);
  }

  button.tok:hover {
    text-decoration: underline;
  }

  .tok-code {
    padding: 0 4px;
    border-radius: 4px;
    background: var(--bg-surface-active);
    font-family: var(--font-mono);
    font-size: 0.9em;
  }

  .shots {
    list-style: none;
    margin: 7px 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .shot-card {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    min-width: 0;
  }

  .shot-icon {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    background: rgba(168, 85, 247, 0.16);
    color: #c084fc;
  }

  .shot-text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .shot-caption {
    font-size: 12px;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .shot-path {
    font-size: 10.5px;
    font-family: var(--font-mono);
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    direction: rtl;
    text-align: left;
  }

  .mini-btn {
    flex-shrink: 0;
    padding: 3px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    cursor: pointer;
  }

  .mini-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .jump-latest {
    position: absolute;
    left: 50%;
    bottom: 10px;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 999px;
    border: 1px solid var(--accent-border);
    background: var(--glass-pill-bg);
    backdrop-filter: blur(8px);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.25);
    white-space: nowrap;
  }

  .jump-latest:hover {
    background: var(--glass-pill-hover);
  }

  /* ---- Composer ---- */
  .composer {
    flex-shrink: 0;
    border-top: 1px solid var(--border-subtle);
    padding: 8px 12px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    background: var(--bg-surface);
  }

  .mention-row {
    display: flex;
    gap: 4px;
    overflow-x: auto;
    scrollbar-width: none;
  }

  .mention-row::-webkit-scrollbar {
    display: none;
  }

  .mention-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11px;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
  }

  .mention-chip:hover {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .chip-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .chip-dot.st-working {
    background: #10b981;
  }

  .chip-dot.st-waiting {
    background: #60a5fa;
  }

  .chip-dot.st-stopped {
    background: #f59e0b;
  }

  .composer-error {
    margin: 0;
    padding: 5px 8px;
    border-radius: 6px;
    background: rgba(229, 72, 77, 0.12);
    color: var(--danger);
    font-size: 11.5px;
  }

  .composer-box {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding: 6px 6px 6px 10px;
    border-radius: 10px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    transition: border-color 120ms ease, box-shadow 120ms ease;
  }

  .composer-box:focus-within {
    border-color: var(--accent-border);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .composer-box.disabled {
    opacity: 0.55;
  }

  .composer-input {
    flex: 1;
    min-height: 22px;
    max-height: 140px;
    padding: 3px 0;
    border: none;
    outline: none;
    resize: none;
    background: transparent;
    color: var(--text-primary);
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.45;
  }

  .composer-input::placeholder {
    color: var(--text-muted);
  }

  .composer-input:disabled {
    cursor: not-allowed;
  }

  .send-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: var(--accent-color);
    color: #fff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
    transition: background-color 120ms ease, opacity 120ms ease;
  }

  .send-btn:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .send-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .composer-hint {
    margin: 0;
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .composer-hint kbd {
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 0 4px;
    border-radius: 3px;
    border: 1px solid var(--border-subtle);
    background: var(--sidebar-slot-bg);
  }

  .spinner {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid rgba(255, 255, 255, 0.35);
    border-top-color: #fff;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  button:focus-visible,
  .tok:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }
</style>
