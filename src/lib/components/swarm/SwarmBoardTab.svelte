<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import {
    swarmStore,
    swarmShotSrc,
    SWARM_STATE_GLYPH,
    SWARM_STATE_LABEL
  } from '../../stores/swarm.svelte';
  import { store } from '../../stores/app.svelte';
  import { handleMarkdownClickEvent, renderMarkdown } from '../../markdown';
  import type {
    SwarmBoardMessage,
    SwarmChannel,
    SwarmScreenshotRef,
    SwarmVisualState
  } from '../../swarmTypes';

  interface Props {
    onSelectMember?: (name: string) => void;
  }
  let { onSelectMember }: Props = $props();

  const uid = $props.id();
  /** The human posts (and is mentioned) as the coordinator. */
  const ME = 'coordinator';
  const CLAMP_LINES = 8;
  const ANNOUNCE_MIN_GAP_MS = 5000;

  // ---------------------------------------------------------------------------
  // Markdown + token rendering
  // ---------------------------------------------------------------------------

  const TOKEN_RE = /@([A-Za-z0-9][A-Za-z0-9_-]*)|#(\d+)(?![\w-])|#([a-z][a-z0-9_-]*)/g;
  const SKIP_TAG_RE = /^<(\/?)(code|pre|a|button)\b/i;

  /**
   * Second pass over the sanitized markdown HTML: turn @member / #seq / #channel in text nodes
   * into buttons. Text between tags is already HTML-escaped, so a raw `<` only ever starts a tag.
   */
  function linkTokens(html: string, names: Set<string>, seqs: Set<number>, chans: Set<string>): string {
    let skip = 0;
    return html
      .replace(/<(h[1-6]) id="[^"]*">/g, '<$1>')
      .split(/(<[^>]+>)/)
      .map((part) => {
        if (part.startsWith('<')) {
          const m = SKIP_TAG_RE.exec(part);
          if (m) skip = Math.max(0, skip + (m[1] ? -1 : 1));
          return part;
        }
        if (skip > 0 || !part) return part;
        return part.replace(TOKEN_RE, (full, name, seq, chan, offset: number, str: string) => {
          const prev = offset > 0 ? str[offset - 1] : '';
          // Skip email/path/entity-like matches (`a@b.com`, `foo#bar`, `&#39;`).
          if (prev && /[\w@#./&]/.test(prev)) return full;
          if (name !== undefined) {
            return names.has(name)
              ? `<button type="button" class="tok tok-mention" data-tok-member="${name}" aria-label="Show member @${name}">@${name}</button>`
              : `<span class="tok tok-mention static">@${name}</span>`;
          }
          if (seq !== undefined) {
            return seqs.has(Number(seq))
              ? `<button type="button" class="tok tok-seq" data-tok-seq="${seq}" aria-label="Jump to message #${seq}">#${seq}</button>`
              : `<span class="tok tok-seq static">#${seq}</span>`;
          }
          return chans.has(chan)
            ? `<button type="button" class="tok tok-chan" data-tok-chan="${chan}" aria-label="Show channel #${chan}">#${chan}</button>`
            : full;
        });
      })
      .join('');
  }

  function plainExcerpt(text: string, max = 60): string {
    const flat = text
      .replace(/```[\s\S]*?```/g, ' ')
      .replace(/[#>*_`|-]+/g, ' ')
      .replace(/\s+/g, ' ')
      .trim();
    return flat.length > max ? `${flat.slice(0, max - 1)}…` : flat;
  }

  function lineCount(text: string): number {
    return text.trim().split('\n').length;
  }

  // ---------------------------------------------------------------------------
  // Derived data
  // ---------------------------------------------------------------------------

  type PostFilter = 'all' | 'me' | 'done' | 'stalls';

  let query = $state('');
  let postFilter = $state<PostFilter>('all');
  let draft = $state('');
  let sending = $state(false);
  let flashSeq = $state<number | null>(null);
  let now = $state(Date.now());
  let expanded = $state<Record<number, boolean>>({});
  let overflowing = $state<Record<number, boolean>>({});
  let failedShots = $state<Record<string, boolean>>({});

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
  const writableChannels = $derived(channels.filter((c) => !c.archived));

  const channelCounts = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const m of board) counts.set(m.channel, (counts.get(m.channel) ?? 0) + 1);
    return counts;
  });

  const knownNames = $derived(new Set(['coordinator', ...members.map((m) => m.name)]));
  const activeMembers = $derived(members.filter((m) => m.state !== 'killed' && m.name !== ME));
  const boardSeqs = $derived(new Set(board.map((m) => m.seq)));
  const bySeq = $derived(new Map(board.map((m) => [m.seq, m] as const)));
  /** seq -> later posts that reference it. */
  const repliesTo = $derived.by(() => {
    const map = new Map<number, number[]>();
    for (const m of board) {
      for (const r of m.seq_refs ?? []) {
        if (r >= m.seq || !bySeq.has(r)) continue;
        const list = map.get(r);
        if (list) list.push(m.seq);
        else map.set(r, [m.seq]);
      }
    }
    return map;
  });

  function mentionsMe(m: SwarmBoardMessage): boolean {
    return (m.mentions ?? []).includes(ME) || m.text.includes(`@${ME}`);
  }

  const filterCounts = $derived.by(() => {
    const base = swarmStore.boardMessages;
    return {
      all: base.length,
      me: base.filter(mentionsMe).length,
      done: base.filter((m) => m.is_done).length,
      stalls: base.filter((m) => m.is_stall).length
    };
  });

  const filtered = $derived.by<SwarmBoardMessage[]>(() => {
    let base = swarmStore.boardMessages;
    if (postFilter === 'me') base = base.filter(mentionsMe);
    else if (postFilter === 'done') base = base.filter((m) => m.is_done);
    else if (postFilter === 'stalls') base = base.filter((m) => m.is_stall);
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

  const bodyHtml = $derived(
    new Map(
      filtered.map((m) => [m.seq, linkTokens(renderMarkdown(m.text), knownNames, boardSeqs, channelNames)] as const)
    )
  );

  // ---------------------------------------------------------------------------
  // Unread divider ("new since you left")
  // ---------------------------------------------------------------------------

  let readMark = $state<number | null>(null);
  let markSwarm: string | null = null;
  let markHead = 0;

  $effect(() => {
    const id = swarmStore.selectedSwarmId;
    const snap = snapshot;
    if (!id || !snap || snap.meta.id !== id) return;
    const head = snap.meta.head_seq;
    untrack(() => {
      if (markSwarm !== id) {
        if (markSwarm) swarmStore.setBoardReadMark(markSwarm, markHead);
        markSwarm = id;
        const coordinator = snap.members.find((m) => m.name === ME);
        readMark = swarmStore.boardReadMark(id) ?? coordinator?.last_read_seq ?? null;
      }
      markHead = head;
    });
  });

  const firstUnreadSeq = $derived.by(() => {
    if (readMark === null || readMark <= 0) return null;
    const mark = readMark;
    if (!filtered.some((m) => m.seq <= mark)) return null;
    return filtered.find((m) => m.seq > mark && m.author !== ME)?.seq ?? null;
  });
  const unreadCount = $derived(
    readMark === null ? 0 : filtered.filter((m) => m.seq > (readMark ?? 0) && m.author !== ME).length
  );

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

  // Consume cross-tab deep links (SWARM-01). Declared before the scroll effect so a pending
  // jump is in flight before that effect would otherwise pin the feed to the bottom.
  $effect(() => {
    const focus = swarmStore.boardFocus;
    if (!focus || !snapshot) return;
    untrack(() => {
      swarmStore.boardFocus = null;
      if (focus.seq != null) {
        void jumpToSeq(focus.seq);
      } else if (focus.author) {
        postFilter = 'all';
        query = `@${focus.author}`;
        swarmStore.setSelectedChannel('all');
      }
    });
  });

  // React to new messages / view changes.
  $effect(() => {
    const list = filtered;
    const newest = list.length ? list[list.length - 1].seq : 0;
    const viewKey = `${swarmStore.selectedSwarmId}|${selectedChannel}|${query}|${postFilter}`;
    untrack(() => {
      const viewChanged = viewKey !== lastViewKey;
      lastViewKey = viewKey;
      if (viewChanged) {
        lastSeenSeq = newest;
        unseen = 0;
        // A #seq jump positions the feed itself; don't yank it to the bottom.
        if (!jumpInFlight && !swarmStore.boardFocus) void tick().then(() => scrollToBottom(false));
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
    if (!boardSeqs.has(seq)) {
      store.showToast(`Post #${seq} isn't on this board yet`);
      return;
    }
    jumpInFlight = true;
    try {
      if (!filtered.some((m) => m.seq === seq)) {
        query = '';
        postFilter = 'all';
        swarmStore.setSelectedChannel('all');
      }
      await tick();
      await tick();
    } finally {
      jumpInFlight = false;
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

  /** Resolves false on failure so copy-feedback callers don't report success. */
  async function copyText(text: string, okMsg: string): Promise<boolean> {
    try {
      if (window.clankers?.copyText) await window.clankers.copyText(text);
      else await navigator.clipboard.writeText(text);
      store.showToast(okMsg, { variant: 'success' });
      return true;
    } catch {
      store.showToast("Couldn't copy to the clipboard", { variant: 'error' });
      return false;
    }
  }

  function onBodyClick(e: MouseEvent) {
    const tok = (e.target as HTMLElement | null)?.closest<HTMLElement>(
      '[data-tok-member],[data-tok-seq],[data-tok-chan]'
    );
    if (tok) {
      e.preventDefault();
      if (tok.dataset.tokMember) selectMember(tok.dataset.tokMember);
      else if (tok.dataset.tokSeq) void jumpToSeq(Number(tok.dataset.tokSeq));
      else if (tok.dataset.tokChan) selectChannel(tok.dataset.tokChan);
      return;
    }
    handleMarkdownClickEvent(e, {
      onOpenFile: (filePath, lineStart, lineEnd) =>
        void store.openDocFile(filePath, lineStart, lineEnd),
      onCopyCode: (code) => copyText(code, 'Code copied'),
      onOpenUrl: (url) => {
        if (window.clankers?.openExternal) void window.clankers.openExternal(url);
        else window.open(url, '_blank', 'noopener,noreferrer');
      },
      onAnchor: () => {}
    });
  }

  // ---------------------------------------------------------------------------
  // Long-post clamping
  // ---------------------------------------------------------------------------

  function isExpanded(m: SwarmBoardMessage): boolean {
    return expanded[m.seq] ?? false;
  }

  function toggleExpanded(seq: number) {
    expanded = { ...expanded, [seq]: !(expanded[seq] ?? false) };
  }

  /** Records whether a clamped body actually overflows, so short posts get no toggle. */
  function measureClamp(node: HTMLElement, seq: number) {
    const check = () => {
      if (node.dataset.clamp !== '1') return;
      const over = node.scrollHeight > node.clientHeight + 2;
      if (over !== (overflowing[seq] ?? false)) overflowing = { ...overflowing, [seq]: over };
    };
    const ro = new ResizeObserver(check);
    ro.observe(node);
    return {
      destroy() {
        ro.disconnect();
      }
    };
  }

  // ---------------------------------------------------------------------------
  // Screenshot lightbox
  // ---------------------------------------------------------------------------

  let lightbox = $state<SwarmScreenshotRef | null>(null);
  let lightboxEl = $state<HTMLDialogElement | null>(null);

  let lightboxReturnEl: HTMLElement | null = null;

  async function openLightbox(shot: SwarmScreenshotRef) {
    lightboxReturnEl = document.activeElement as HTMLElement | null;
    lightbox = shot;
    await tick();
    lightboxEl?.showModal();
  }

  function closeLightbox() {
    lightboxEl?.close();
  }

  // The dialog unmounts on close, so hand focus back to the thumbnail that opened it.
  async function onLightboxClosed() {
    lightbox = null;
    const el = lightboxReturnEl;
    lightboxReturnEl = null;
    await tick();
    if (el?.isConnected) el.focus();
  }

  // Native Escape fires `cancel` but the keydown still bubbles to the app shell, which would
  // also close the workspace drawer.
  function onLightboxKeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    closeLightbox();
  }

  function shotKey(seq: number, i: number): string {
    return `${seq}:${i}`;
  }

  function baseName(path: string): string {
    const parts = path.split(/[\\/]/);
    return parts[parts.length - 1] || path;
  }

  // ---------------------------------------------------------------------------
  // Debounced live announcements (the feed itself is aria-live="off")
  // ---------------------------------------------------------------------------

  let announcedSeq = 0;
  let announceSwarm: string | null = null;
  let pendingAuthors: string[] = [];
  let pendingCount = 0;
  let lastAnnounceAt = 0;
  let announceTimer: ReturnType<typeof setTimeout> | null = null;

  function flushAnnouncement() {
    announceTimer = null;
    if (pendingCount === 0) return;
    // Never talk over someone reading the feed; try again later.
    if (feedEl && document.activeElement && feedEl.contains(document.activeElement)) {
      announceTimer = setTimeout(flushAnnouncement, ANNOUNCE_MIN_GAP_MS);
      return;
    }
    const who = pendingAuthors.slice(0, 3).map((a) => `@${a}`).join(', ');
    const more = pendingAuthors.length > 3 ? ` and ${pendingAuthors.length - 3} more` : '';
    swarmStore.announce(`${pendingCount} new post${pendingCount === 1 ? '' : 's'} from ${who}${more}`);
    pendingAuthors = [];
    pendingCount = 0;
    lastAnnounceAt = Date.now();
  }

  $effect(() => {
    const id = swarmStore.selectedSwarmId;
    const list = board;
    const newest = list.length ? list[list.length - 1].seq : 0;
    untrack(() => {
      if (announceSwarm !== id) {
        announceSwarm = id;
        announcedSeq = newest;
        pendingAuthors = [];
        pendingCount = 0;
        return;
      }
      if (newest <= announcedSeq) return;
      for (const m of list) {
        if (m.seq <= announcedSeq || m.author === ME) continue;
        pendingCount += 1;
        if (!pendingAuthors.includes(m.author)) pendingAuthors.push(m.author);
      }
      announcedSeq = newest;
      if (pendingCount > 0 && !announceTimer) {
        const wait = Math.max(1000, ANNOUNCE_MIN_GAP_MS - (Date.now() - lastAnnounceAt));
        announceTimer = setTimeout(flushAnnouncement, wait);
      }
    });
  });

  // ---------------------------------------------------------------------------
  // Composer
  // ---------------------------------------------------------------------------

  /** Explicit channel picked in the composer; null follows the channel filter. */
  let composeChannel = $state<string | null>(null);
  let mentionsExpanded = $state(false);
  let mentionRowW = $state(0);

  $effect(() => {
    void selectedChannel;
    untrack(() => (composeChannel = null));
  });

  const targetChannel = $derived(composeChannel ?? (selectedChannel === 'all' ? 'main' : selectedChannel));
  const canSend = $derived(!isStopped && !sending && draft.trim().length > 0 && !!swarmStore.selectedSwarmId);
  // Two wrapped rows of ~92px chips, minus one slot for the "+N" chip.
  const mentionLimit = $derived(
    mentionsExpanded ? Infinity : Math.max(3, Math.floor((mentionRowW || 280) / 92) * 2 - 1)
  );
  const shownMentions = $derived(activeMembers.slice(0, mentionLimit));
  const hiddenMentions = $derived(Math.max(0, activeMembers.length - shownMentions.length));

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
      const ok = await swarmStore.postMessage(text, targetChannel, ME);
      if (ok) {
        draft = '';
        closeAutocomplete();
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

  // --- @ / # autocomplete (combobox on the textarea) ---

  interface Suggestion {
    id: string;
    insert: string;
    label: string;
    meta: string;
    state?: SwarmVisualState;
  }

  let acOpen = $state(false);
  let acItems = $state<Suggestion[]>([]);
  let acIndex = $state(0);
  let acRange: { start: number; end: number } | null = null;
  let acKey = '';
  const listboxId = `${uid}-ac`;

  function shortModel(model: string): string {
    return model.replace(/^(claude|agy|cursor):/, '').replace(/-preview$/, '');
  }

  function memberSuggestions(q: string): Suggestion[] {
    return activeMembers
      .filter((m) => m.name.toLowerCase().includes(q))
      .sort((a, b) => Number(!a.name.startsWith(q)) - Number(!b.name.startsWith(q)))
      .slice(0, 8)
      .map((m) => {
        const vs = swarmStore.visualState(m);
        return {
          id: `m-${m.name}`,
          insert: `@${m.name}`,
          label: `@${m.name}`,
          meta: `${SWARM_STATE_LABEL[vs]} · ${shortModel(m.model)}`,
          state: vs
        };
      });
  }

  function hashSuggestions(q: string): Suggestion[] {
    const out: Suggestion[] = [];
    if (/^\d*$/.test(q)) {
      for (let i = board.length - 1; i >= 0 && out.length < 6; i--) {
        const m = board[i];
        if (!String(m.seq).startsWith(q)) continue;
        out.push({
          id: `s-${m.seq}`,
          insert: `#${m.seq}`,
          label: `#${m.seq}`,
          meta: `@${m.author} · ${plainExcerpt(m.text, 40)}`
        });
      }
    }
    if (!/^\d+$/.test(q)) {
      for (const c of writableChannels) {
        if (out.length >= 9) break;
        if (!c.name.startsWith(q)) continue;
        out.push({ id: `c-${c.name}`, insert: `#${c.name}`, label: `#${c.name}`, meta: c.topic || 'channel' });
      }
    }
    return out;
  }

  function closeAutocomplete() {
    acOpen = false;
    acItems = [];
    acRange = null;
    acKey = '';
  }

  function updateAutocomplete() {
    const el = textareaEl;
    if (!el || el.selectionStart !== el.selectionEnd) return closeAutocomplete();
    const caret = el.selectionStart;
    const m = /(^|[\s(])([@#])([\w-]*)$/.exec(draft.slice(0, caret));
    if (!m) return closeAutocomplete();
    const q = m[3].toLowerCase();
    const items = m[2] === '@' ? memberSuggestions(q) : hashSuggestions(q);
    if (items.length === 0) return closeAutocomplete();
    const key = `${m[2]}${q}`;
    if (key !== acKey) acIndex = 0;
    acKey = key;
    acItems = items;
    acIndex = Math.min(acIndex, items.length - 1);
    acRange = { start: caret - m[3].length - 1, end: caret };
    acOpen = true;
  }

  async function applySuggestion(item: Suggestion) {
    const range = acRange;
    if (!range) return;
    const after = draft.slice(range.end);
    const glue = /^\s/.test(after) ? '' : ' ';
    draft = `${draft.slice(0, range.start)}${item.insert}${glue}${after}`;
    const caret = range.start + item.insert.length + glue.length;
    closeAutocomplete();
    await tick();
    autosize();
    textareaEl?.focus();
    textareaEl?.setSelectionRange(caret, caret);
  }

  function onComposerKeydown(e: KeyboardEvent) {
    if (acOpen && acItems.length > 0) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const delta = e.key === 'ArrowDown' ? 1 : -1;
        acIndex = (acIndex + delta + acItems.length) % acItems.length;
        return;
      }
      if ((e.key === 'Enter' && !e.shiftKey) || e.key === 'Tab') {
        e.preventDefault();
        void applySuggestion(acItems[acIndex]);
        return;
      }
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closeAutocomplete();
        return;
      }
    }
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void send();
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
    if (announceTimer) clearTimeout(announceTimer);
    if (markSwarm) swarmStore.setBoardReadMark(markSwarm, markHead);
  });

  const FILTERS: { id: PostFilter; label: string; aria: string }[] = [
    { id: 'all', label: 'All', aria: 'All posts' },
    { id: 'me', label: '@me', aria: `Posts mentioning @${ME}` },
    { id: 'done', label: 'Done', aria: 'Done reports' },
    { id: 'stalls', label: 'Stalls', aria: 'Stall alerts' }
  ];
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
        All channels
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
    <div class="filter-row">
      <div class="filter-pills" role="group" aria-label="Show posts">
        {#each FILTERS as f (f.id)}
          <button
            type="button"
            class="filter-pill"
            class:active={postFilter === f.id}
            aria-pressed={postFilter === f.id}
            aria-label={`${f.aria}, ${filterCounts[f.id]}`}
            onclick={() => (postFilter = f.id)}
          >
            {f.label}
            {#if f.id !== 'all' && filterCounts[f.id] > 0}
              <span class="chan-count" aria-hidden="true">{filterCounts[f.id]}</span>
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
  </div>

  <!-- Feed -->
  <div class="feed-wrap">
    <!-- Scrollable log must be keyboard-focusable so it can be scrolled without a mouse (WCAG 2.1.1).
         aria-live is off: new posts are summarised through the panel's debounced status region. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      class="feed"
      bind:this={feedEl}
      onscroll={onFeedScroll}
      role="log"
      aria-live="off"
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
          {:else if postFilter !== 'all'}
            <p class="empty-title">No {FILTERS.find((f) => f.id === postFilter)?.aria.toLowerCase()} here yet</p>
            <button type="button" class="link-btn" onclick={() => (postFilter = 'all')}>Show all posts</button>
          {:else}
            <p class="empty-title">No messages in #{selectedChannel} yet</p>
            <button type="button" class="link-btn" onclick={() => selectChannel('all')}>Show all channels</button>
          {/if}
        </div>
      {:else}
        {#each filtered as msg (msg.seq)}
          {@const open = isExpanded(msg)}
          {@const collapsed = !open}
          {@const lines = lineCount(msg.text)}
          {@const canToggle = overflowing[msg.seq] ?? false}
          {@const refs = (msg.seq_refs ?? []).filter((r) => r !== msg.seq && bySeq.has(r)).slice(0, 2)}
          {@const replies = repliesTo.get(msg.seq) ?? []}
          {#if firstUnreadSeq === msg.seq}
            <div class="unread-divider" role="separator" aria-label={`${unreadCount} new since you left`}>
              <span>New since you left · {unreadCount}</span>
            </div>
          {/if}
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

            {#if refs.length > 0}
              <div class="reply-strip">
                {#each refs as r (r)}
                  {@const target = bySeq.get(r)}
                  {#if target}
                    <button
                      type="button"
                      class="reply-ref"
                      aria-label={`In reply to #${r} by @${target.author}: ${plainExcerpt(target.text)}. Jump to it`}
                      onclick={() => jumpToSeq(r)}
                    >
                      <span aria-hidden="true">↳</span>
                      <span class="mono">#{r}</span>
                      <span class="reply-author">@{target.author}</span>
                      <span class="reply-excerpt">“{plainExcerpt(target.text)}”</span>
                    </button>
                  {/if}
                {/each}
              </div>
            {/if}

            <!-- Token buttons inside the rendered markdown are real <button>s; this only delegates their clicks. -->
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
            <div
              id={`swarm-msg-body-${msg.seq}`}
              class="msg-body md-content selectable"
              class:clamped={collapsed && !msg.is_done}
              class:first-line={collapsed && msg.is_done}
              class:fade={collapsed && canToggle}
              data-clamp={collapsed ? '1' : '0'}
              style:--clamp-lines={CLAMP_LINES}
              use:measureClamp={msg.seq}
              onclick={onBodyClick}
            >
              {@html bodyHtml.get(msg.seq) ?? ''}
            </div>

            {#if canToggle || open}
              <button
                type="button"
                class="more-btn"
                aria-expanded={open}
                aria-controls={`swarm-msg-body-${msg.seq}`}
                onclick={() => toggleExpanded(msg.seq)}
              >
                {open ? 'Show less' : `Show more · ${lines} line${lines === 1 ? '' : 's'}`}
              </button>
            {/if}

            {#if msg.screenshots?.length > 0}
              <ul class="shots" aria-label="Screenshots">
                {#each msg.screenshots as shot, si (si)}
                  {@const key = shotKey(msg.seq, si)}
                  {@const src = swarmShotSrc(shot.path)}
                  {@const caption = shot.caption?.trim() || baseName(shot.path) || 'Screenshot'}
                  <li class="shot-card">
                    <button
                      type="button"
                      class="shot-thumb"
                      aria-label={`Preview screenshot: ${caption}`}
                      onclick={() => openLightbox(shot)}
                    >
                      {#if src && !failedShots[key]}
                        <img
                          {src}
                          alt=""
                          loading="lazy"
                          onerror={() => (failedShots = { ...failedShots, [key]: true })}
                        />
                      {:else}
                        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                          <rect x="3" y="4" width="18" height="16" rx="2" /><circle cx="9" cy="10" r="2" /><path d="m21 16-5-5-9 9" />
                        </svg>
                      {/if}
                    </button>
                    <span class="shot-text">
                      <span class="shot-caption">{caption}</span>
                      <span class="shot-path selectable" title={shot.path}>{shot.path || 'Path unavailable'}</span>
                    </span>
                    {#if shot.path}
                      <button
                        type="button"
                        class="mini-btn"
                        aria-label={`Copy screenshot path ${shot.path}`}
                        onclick={() => copyText(shot.path, 'Screenshot path copied')}
                      >Copy path</button>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}

            {#if replies.length > 0}
              {@const latest = replies[replies.length - 1]}
              <button
                type="button"
                class="replies-btn"
                aria-label={`${replies.length} ${replies.length === 1 ? 'reply' : 'replies'}. Jump to latest, #${latest}`}
                onclick={() => jumpToSeq(latest)}
              >
                ↩ {replies.length} {replies.length === 1 ? 'reply' : 'replies'}
              </button>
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
      <div class="mention-row" role="group" aria-label="Quick mentions" bind:clientWidth={mentionRowW}>
        {#each shownMentions as m (m.name)}
          {@const vs = swarmStore.visualState(m)}
          <button
            type="button"
            class="mention-chip"
            aria-label={`Mention @${m.name} (${SWARM_STATE_LABEL[vs].toLowerCase()})`}
            onclick={() => insertToken(`@${m.name}`)}
          >
            <span class="st-glyph st-{vs}" aria-hidden="true">{SWARM_STATE_GLYPH[vs]}</span>@{m.name}
          </button>
        {/each}
        {#if hiddenMentions > 0 || mentionsExpanded}
          <button
            type="button"
            class="mention-chip more"
            aria-expanded={mentionsExpanded}
            aria-label={mentionsExpanded ? 'Show fewer members' : `Show ${hiddenMentions} more members`}
            onclick={() => (mentionsExpanded = !mentionsExpanded)}
          >
            {mentionsExpanded ? 'Less' : `+${hiddenMentions}`}
          </button>
        {/if}
      </div>
    {/if}

    {#if acOpen && acItems.length > 0}
      <!-- Keyboard lives on the combobox textarea; options only need pointer handling. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <ul class="ac-list" id={listboxId} role="listbox" aria-label="Suggestions">
        {#each acItems as item, i (item.id)}
          <li
            id={`${listboxId}-${i}`}
            role="option"
            class="ac-item"
            class:active={i === acIndex}
            aria-selected={i === acIndex}
            onmousedown={(e) => e.preventDefault()}
            onclick={() => applySuggestion(item)}
          >
            {#if item.state}
              <span class="st-glyph st-{item.state}" aria-hidden="true">{SWARM_STATE_GLYPH[item.state]}</span>
            {/if}
            <span class="ac-label">{item.label}</span>
            <span class="ac-meta">{item.meta}</span>
          </li>
        {/each}
      </ul>
    {/if}

    <div class="composer-box" class:disabled={isStopped}>
      <span class="chan-target" title={`Posting to #${targetChannel}`}>
        <span aria-hidden="true">→</span>
        <label class="sr-only" for={`${uid}-chan`}>Post to channel</label>
        <select
          id={`${uid}-chan`}
          class="chan-select"
          value={targetChannel}
          disabled={isStopped}
          onchange={(e) => (composeChannel = (e.currentTarget as HTMLSelectElement).value)}
        >
          {#each writableChannels as c (c.name)}
            <option value={c.name}>#{c.name}</option>
          {/each}
          {#if !writableChannels.some((c) => c.name === targetChannel)}
            <option value={targetChannel}>#{targetChannel}</option>
          {/if}
        </select>
      </span>
      <textarea
        bind:this={textareaEl}
        bind:value={draft}
        class="composer-input"
        rows="1"
        role="combobox"
        aria-label={`Post to #${targetChannel} as @${ME}`}
        aria-autocomplete="list"
        aria-expanded={acOpen}
        aria-controls={acOpen ? listboxId : undefined}
        aria-activedescendant={acOpen && acItems.length > 0 ? `${listboxId}-${acIndex}` : undefined}
        placeholder={isStopped ? 'Clank is stopped' : `Message as @${ME} — type @ or # for suggestions`}
        disabled={isStopped}
        oninput={() => {
          autosize();
          updateAutocomplete();
        }}
        onclick={updateAutocomplete}
        onkeyup={(e) => {
          if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') updateAutocomplete();
        }}
        onblur={closeAutocomplete}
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
      <kbd>Enter</kbd> to send · <kbd>Shift</kbd>+<kbd>Enter</kbd> newline · <kbd>@</kbd>/<kbd>#</kbd> autocomplete
    </p>
  </form>

  {#if lightbox}
    {@const src = swarmShotSrc(lightbox.path)}
    {@const shot = lightbox}
    <!-- Native modal dialog: focus trap + Escape for free; clicking the backdrop closes it. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <dialog
      bind:this={lightboxEl}
      class="lightbox"
      aria-label={`Screenshot: ${shot.caption?.trim() || baseName(shot.path)}`}
      onclose={onLightboxClosed}
      onkeydown={onLightboxKeydown}
      onclick={(e) => {
        if (e.target === e.currentTarget) closeLightbox();
      }}
    >
      <div class="lb-body">
        {#if src}
          <img {src} alt={shot.caption?.trim() || baseName(shot.path)} />
        {:else}
          <p class="empty-sub">This screenshot can't be previewed here.</p>
        {/if}
        <div class="lb-bar">
          <span class="lb-caption">
            <strong>{shot.caption?.trim() || baseName(shot.path)}</strong>
            <span class="muted">@{shot.author} · #{shot.seq}</span>
          </span>
          {#if shot.path}
            <button type="button" class="mini-btn" onclick={() => copyText(shot.path, 'Screenshot path copied')}>
              Copy path
            </button>
          {/if}
          <button type="button" class="mini-btn" onclick={closeLightbox}>Close</button>
        </div>
      </div>
    </dialog>
  {/if}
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
    color: var(--accent-text);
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
    color: var(--accent-text);
  }

  .filter-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .filter-pills {
    display: inline-flex;
    gap: 3px;
    flex-shrink: 0;
  }

  .filter-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .filter-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .filter-pill.active {
    background: var(--bg-surface-active);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .search-wrap {
    position: relative;
    display: flex;
    align-items: center;
    flex: 1;
    min-width: 140px;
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
    box-shadow: inset 0 0 0 2px var(--focus-ring);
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
    color: var(--accent-text);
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
    box-shadow: inset 2px 0 0 var(--success);
  }

  .msg.is-stall {
    box-shadow: inset 2px 0 0 var(--warning);
  }

  .unread-divider {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent-text);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .unread-divider::before,
  .unread-divider::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--accent-border);
  }

  .msg:focus-visible {
    border-color: var(--focus-ring);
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
    color: var(--accent-text);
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
    background: var(--success-soft);
    color: var(--success);
    border: 1px solid var(--success-border);
  }

  .status-chip.stall {
    background: var(--warning-soft);
    color: var(--warning);
    border: 1px solid var(--warning-border);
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
    overflow-wrap: anywhere;
    word-break: break-word;
    user-select: text;
    -webkit-user-select: text;
  }

  .msg-body.clamped,
  .msg-body.first-line {
    overflow: hidden;
  }

  .msg-body.clamped {
    max-height: calc(1.55em * var(--clamp-lines, 8));
  }

  /* [done] reports collapse to their first line. */
  .msg-body.first-line {
    max-height: calc(1.55em * 1.6);
  }

  .msg-body.fade {
    -webkit-mask-image: linear-gradient(to bottom, #000 calc(100% - 2.2em), transparent);
    mask-image: linear-gradient(to bottom, #000 calc(100% - 2.2em), transparent);
  }

  .msg-body.first-line.fade {
    -webkit-mask-image: linear-gradient(to bottom, #000 55%, transparent);
    mask-image: linear-gradient(to bottom, #000 55%, transparent);
  }

  .msg-body :global(.tok) {
    display: inline;
    padding: 0 3px;
    margin: 0;
    border: none;
    border-radius: 4px;
    font: inherit;
    line-height: inherit;
  }

  .msg-body :global(button.tok) {
    cursor: pointer;
  }

  .msg-body :global(.tok-mention) {
    background: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 500;
  }

  .msg-body :global(.tok-mention.static) {
    background: var(--sidebar-slot-bg);
    color: var(--text-secondary);
  }

  .msg-body :global(.tok-seq) {
    background: var(--skill-blue-bg);
    color: var(--skill-blue);
    font-family: var(--font-mono);
    font-size: 0.92em;
  }

  .msg-body :global(.tok-seq.static) {
    background: transparent;
    color: var(--text-secondary);
  }

  .msg-body :global(.tok-chan) {
    background: transparent;
    color: var(--skill-blue);
  }

  .msg-body :global(button.tok:hover) {
    text-decoration: underline;
  }

  .msg-body :global(button.tok:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .more-btn,
  .replies-btn {
    margin-top: 4px;
    padding: 1px 4px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .more-btn:hover,
  .replies-btn:hover {
    text-decoration: underline;
  }

  .replies-btn {
    display: block;
    color: var(--text-secondary);
  }

  .reply-strip {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0 0 4px;
  }

  .reply-ref {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
    max-width: 100%;
    padding: 2px 6px;
    border: none;
    border-left: 2px solid var(--border-medium);
    border-radius: 0 5px 5px 0;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    text-align: left;
    cursor: pointer;
  }

  .reply-ref:hover {
    border-left-color: var(--accent-color);
    color: var(--text-primary);
  }

  .reply-author {
    font-weight: 600;
    flex-shrink: 0;
  }

  .reply-excerpt {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-muted);
  }

  .mono {
    font-family: var(--font-mono);
    flex-shrink: 0;
  }

  .muted {
    color: var(--text-muted);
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

  .shot-thumb {
    width: 96px;
    height: 60px;
    flex-shrink: 0;
    padding: 0;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    cursor: zoom-in;
  }

  .shot-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top center;
    display: block;
  }

  .shot-thumb:hover {
    border-color: var(--accent-border);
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
    color: var(--accent-text);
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
    position: relative;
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
    flex-wrap: wrap;
    gap: 4px;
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
    color: var(--accent-text);
  }

  .mention-chip.more {
    font-weight: 600;
    color: var(--text-primary);
  }

  /* Shape + shared token colour per state, so state never relies on colour alone. */
  .st-glyph {
    display: inline-block;
    width: 1em;
    flex-shrink: 0;
    text-align: center;
    font-size: 9px;
    line-height: 1;
    color: var(--swarm-st-stopped);
  }

  .st-glyph.st-working {
    color: var(--swarm-st-working);
    animation: st-pulse 1.6s ease-in-out infinite;
  }

  .st-glyph.st-waiting {
    color: var(--swarm-st-waiting);
  }

  .st-glyph.st-killed {
    color: var(--swarm-st-killed);
  }

  .st-glyph.st-attention {
    color: var(--swarm-st-attention);
  }

  @keyframes st-pulse {
    50% {
      opacity: 0.4;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .st-glyph.st-working {
      animation: none;
    }
  }

  .ac-list {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: calc(100% - 4px);
    z-index: 5;
    margin: 0;
    padding: 4px;
    list-style: none;
    max-height: 220px;
    overflow-y: auto;
    border-radius: 9px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
  }

  .ac-item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 7px;
    border-radius: 6px;
    font-size: 12px;
    cursor: pointer;
    min-width: 0;
  }

  .ac-item.active,
  .ac-item:hover {
    background: var(--accent-soft);
  }

  .ac-label {
    font-weight: 600;
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .ac-meta {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
    font-size: 11px;
  }

  .chan-target {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    height: 24px;
    padding: 0 2px 0 7px;
    margin-bottom: 1px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
  }

  .chan-select {
    max-width: 110px;
    height: 22px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  .chan-select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
    border-radius: 999px;
  }

  .lightbox {
    max-width: min(92vw, 1100px);
    max-height: 90vh;
    padding: 0;
    border: 1px solid var(--border-medium);
    border-radius: 12px;
    background: var(--bg-elevated);
    color: var(--text-primary);
    overflow: hidden;
  }

  .lightbox::backdrop {
    background: rgba(0, 0, 0, 0.6);
  }

  .lb-body {
    display: flex;
    flex-direction: column;
    max-height: 90vh;
  }

  .lb-body img {
    display: block;
    max-width: 100%;
    max-height: calc(90vh - 52px);
    object-fit: contain;
    background: var(--bg-surface);
  }

  .lb-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .lb-caption {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    font-size: 12px;
  }

  .composer-box {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding: 6px 6px 6px 6px;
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

  button:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
</style>
