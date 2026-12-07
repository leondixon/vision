<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import {
    ArrowLeft,
    ArrowRight,
    Check,
    ChevronLeft,
    ChevronRight,
    Hash,
    Send,
    Square
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
  import { appendQuoteToDraft, store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import {
    formatClockTime,
    renderThreadMarkdown,
    handleMarkdownClickEvent,
    stripAcpActivityMarkers,
    isTrivialStatusText
  } from '../markdown';
  import type { ThreadMessage } from '../types';

  interface CardNavItem {
    kind: 'decision' | 'message';
    id: string;
    threadId: string;
    threadSlug: string;
    sideThreadId: string | null;
    resolved: boolean;
  }

  let replyDraft = $state('');
  let loadedDraftKey: string | null = null;
  let scrollEl: HTMLDivElement | undefined = $state();
  let replyTextareaEl: HTMLTextAreaElement | undefined = $state();

  const focus = $derived(store.cardFocus);
  const draftKey = $derived(focus ? `card-focus:${focus.kind}:${focus.id}` : null);
  const thread = $derived(store.activeThread);
  const threadSwatch = $derived.by(() => {
    const participants = thread?.participants ?? [];
    const lead = participants.find((p) => p.is_lead) ?? participants[0];
    return getEffectiveSwatch(lead?.color || '#1884fc', store.settings.accent);
  });
  const knownBotNames = $derived(store.bots.map((b) => b.name));

  const isDecision = $derived(focus?.kind === 'decision');
  const liveDecision = $derived.by(() => {
    if (!focus || focus.kind !== 'decision') return null;
    return (
      store.threadDecisions.find((d) => d.id === focus.id) ??
      (store.activeDecisionId === focus.id ? store.activeDecision : null)
    );
  });
  const liveGlobalCard = $derived.by(() => {
    if (!focus) return null;
    return (
      store.globalActionCards.find(
        (c) =>
          (focus.kind === 'decision' && c.decision_id === focus.id) ||
          (focus.kind === 'message' && c.message_id === focus.id)
      ) ?? null
    );
  });
  const liveMessage = $derived.by((): ThreadMessage | null => {
    if (!focus || focus.kind !== 'message') return null;
    return store.threadMessages.find((m) => m.id === focus.id) ?? null;
  });

  const backingThread = $derived(
    isDecision ? store.activeDecisionThread : store.activeSideThread
  );
  const replies = $derived.by(() => {
    const raw = isDecision ? store.decisionMessages : store.sideThreadMessages;
    return raw.filter((m) => {
      if (m.sender_type === 'system') {
        const kind = m.metadata?.kind;
        if (!kind || kind === 'handoff_pickup') return false;
      }
      return true;
    });
  });
  const thinkingBot = $derived(
    isDecision ? store.activeDecisionThinkingBot : store.activeSideThreadThinkingBot
  );
  const streamingText = $derived(
    isDecision ? store.activeDecisionStreamingText : store.activeSideThreadStreamingText
  );
  const isStreaming = $derived(
    Boolean(
      backingThread &&
        (store.isThreadStreaming(backingThread.id) || thinkingBot !== null)
    )
  );

  const navMode = $derived(focus?.navMode ?? 'actions');

  const cardNavList = $derived.by((): CardNavItem[] => {
    const f = store.cardFocus;
    if (!f) return [];

    if (f.scope === 'global') {
      const pool = store.globalActionCards.filter((c) =>
        f.navMode === 'actions' ? c.kind === 'decision' && !c.resolved : true
      );
      const mapped = pool
        .map((c): CardNavItem | null => {
          if (c.kind === 'decision' && c.decision_id) {
            return {
              kind: 'decision',
              id: c.decision_id,
              threadId: c.thread_id,
              threadSlug: c.thread_slug,
              sideThreadId: c.sub_thread_id,
              resolved: c.resolved
            };
          }
          if (c.message_id) {
            return {
              kind: 'message',
              id: c.message_id,
              threadId: c.thread_id,
              threadSlug: c.thread_slug,
              sideThreadId: c.side_thread_id,
              resolved: false
            };
          }
          return null;
        })
        .filter((x): x is CardNavItem => x !== null);
      if (mapped.length === 0 && f) {
        return [
          {
            kind: f.kind,
            id: f.id,
            threadId: f.threadId,
            threadSlug: thread?.slug ?? 'thread',
            sideThreadId: null,
            resolved: Boolean(liveDecision?.status === 'resolved')
          }
        ];
      }
      return mapped;
    }

    const items: CardNavItem[] = [];
    const tId = thread?.id ?? f.threadId;
    const tSlug = thread?.slug ?? 'thread';
    for (const d of store.threadDecisions) {
      if (f.navMode === 'actions' && d.status === 'resolved') continue;
      items.push({
        kind: 'decision',
        id: d.id,
        threadId: tId,
        threadSlug: tSlug,
        sideThreadId: d.sub_thread_id,
        resolved: d.status === 'resolved'
      });
    }
    if (f.navMode === 'all') {
      for (const m of store.threadMessages) {
        const k = m.metadata?.kind;
        if (k === 'summary' || k === 'goal_card' || k === 'spec_card') {
          items.push({
            kind: 'message',
            id: m.id,
            threadId: tId,
            threadSlug: tSlug,
            sideThreadId: m.side_thread_id ?? null,
            resolved: false
          });
        } else if (k === 'status_update') {
          const st = String(m.metadata?.status ?? '').toLowerCase();
          const body = stripAcpActivityMarkers(m.metadata?.summary || m.content || '');
          const actionable =
            st === 'blocked' ||
            st === 'failed' ||
            (m.artifacts?.length ?? 0) > 0 ||
            (st !== 'in_progress' && !isTrivialStatusText(body) && (m.mentions?.length ?? 0) === 0);
          if (actionable) {
            items.push({
              kind: 'message',
              id: m.id,
              threadId: tId,
              threadSlug: tSlug,
              sideThreadId: m.side_thread_id ?? null,
              resolved: false
            });
          }
        }
      }
    }
    if (!items.some((x) => x.kind === f.kind && x.id === f.id)) {
      items.unshift({
        kind: f.kind,
        id: f.id,
        threadId: f.threadId,
        threadSlug: tSlug,
        sideThreadId: null,
        resolved: Boolean(liveDecision?.status === 'resolved')
      });
    }
    return items;
  });

  const navIndex = $derived.by(() => {
    const f = store.cardFocus;
    if (!f) return 0;
    const idx = cardNavList.findIndex((c) => c.kind === f.kind && c.id === f.id);
    return idx >= 0 ? idx : 0;
  });
  const prevCard = $derived(navIndex > 0 ? cardNavList[navIndex - 1] : null);
  const nextCard = $derived(
    navIndex >= 0 && navIndex < cardNavList.length - 1 ? cardNavList[navIndex + 1] : null
  );

  const returnLabel = $derived.by(() => {
    if (!focus) return 'Back';
    if (focus.returnView === 'decisions') return 'Back to Decisions';
    if (focus.returnView === 'action_cards') return 'Back to Action Cards';
    if (focus.returnView === 'all_agents') return 'Back to All Agents';
    return `Back to #${thread?.slug ?? 'thread'}`;
  });

  const cardBadgeKind = $derived.by(() => {
    if (isDecision) return 'decision';
    const metaKind = liveMessage?.metadata?.kind ?? liveGlobalCard?.kind ?? 'status_update';
    if (metaKind === 'summary' || metaKind === 'outcome') return 'outcome';
    return 'status';
  });

  const cardAuthor = $derived.by(() => {
    if (liveMessage?.sender_bot_id) {
      const b = store.bots.find((x) => x.id === liveMessage.sender_bot_id);
      if (b) return { name: b.name, shape: b.shape, color: b.color };
    }
    if (liveMessage) {
      return {
        name: liveMessage.sender_name,
        shape: liveMessage.sender_shape,
        color: liveMessage.sender_color
      };
    }
    if (liveGlobalCard) {
      return {
        name: liveGlobalCard.sender_name,
        shape: liveGlobalCard.sender_shape,
        color: liveGlobalCard.sender_color
      };
    }
    const lead = store.bots.find((b) => b.id === 'bot-tech-lead') ?? store.bots[0];
    return {
      name: lead?.name ?? 'Tech Lead',
      shape: lead?.shape ?? 'hexagon',
      color: lead?.color ?? '#1884fc'
    };
  });

  const cleanStreamingText = $derived(stripAcpActivityMarkers(streamingText));

  const cardTitle = $derived(
    stripAcpActivityMarkers(
      isDecision
        ? liveDecision?.title ?? liveGlobalCard?.title ?? 'Decision needed'
        : liveGlobalCard?.title ?? ''
    )
  );

  const cardBody = $derived(
    stripAcpActivityMarkers(
      isDecision
        ? liveDecision?.summary ?? liveGlobalCard?.content ?? ''
        : liveMessage?.metadata?.summary ||
            liveMessage?.content ||
            liveGlobalCard?.content ||
            ''
    )
  );

  const cardResolved = $derived(
    isDecision && (liveDecision?.status === 'resolved' || liveGlobalCard?.resolved === true)
  );
  const cardResolution = $derived(
    stripAcpActivityMarkers(liveDecision?.resolution ?? liveGlobalCard?.resolution ?? '')
  );
  const cardTime = $derived(
    liveMessage
      ? formatClockTime(liveMessage.created_at)
      : liveDecision
        ? formatClockTime(liveDecision.updated_at || liveDecision.created_at)
        : liveGlobalCard
          ? formatClockTime(liveGlobalCard.updated_at)
          : ''
  );
  const isGrillDecision = $derived(
    cardBadgeKind === 'decision' &&
      (thread?.workflow?.stage === 'grilling' ||
        store.threadMessages.some(
          (m) => m.metadata?.decision_id === focus?.id && m.metadata?.decision_kind === 'grill'
        ))
  );
  const cardThreadSlug = $derived(
    thread?.slug ?? liveGlobalCard?.thread_slug ?? 'thread'
  );

  interface SuggestedOption {
    label: string;
    resolution: string;
  }

  function extractOptionsFromText(raw: string): SuggestedOption[] {
    const text = raw.trim();
    if (!text) return [];
    const options: SuggestedOption[] = [];
    const seen = new Set<string>();
    const pushOption = (rawLabel: string, rawResolution: string) => {
      const label = rawLabel
        .replace(/[*_`~]/g, '')
        .replace(/^(?:option\s+[a-z0-9]+|choice\s+[a-z0-9]+)\s*[:–—-]\s*/i, '')
        .replace(/\s+/g, ' ')
        .trim();
      const resolution = rawResolution.replace(/[*_`~]/g, '').replace(/\s+/g, ' ').trim();
      if (label.length < 2 || label.length > 64) return;
      const key = label.toLowerCase();
      if (seen.has(key)) return;
      seen.add(key);
      options.push({
        label: label.length > 48 ? `${label.slice(0, 47).trimEnd()}…` : label,
        resolution: resolution.length > 0 ? resolution : label
      });
    };

    // 1. Structured option lines (bullets, numbered, or lettered items)
    for (const line of text.split('\n')) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      // e.g. "- **Option A: SQLite** — fast local store" or "1. **SQLite**: fast local store"
      const boldMatch = trimmed.match(
        /^(?:[-*•]|\d+[.)]|[A-Da-d][.)])\s+\*\*([^*]{2,64})\*\*(?:\s*[:–—-]\s*(.+))?$/
      );
      if (boldMatch) {
        const heading = boldMatch[1].trim();
        const detail = (boldMatch[2] ?? '').trim();
        pushOption(heading, detail ? `${heading}: ${detail}` : heading);
        continue;
      }
      // e.g. "Option A: Use SQLite" or "A) Use SQLite"
      const labeledMatch = trimmed.match(
        /^(?:[-*•]\s+)?(?:option\s+[a-d1-4]|choice\s+[a-d1-4]|[A-D][.)])\s*[:–—-]?\s+(.{3,90})$/i
      );
      if (labeledMatch) {
        const body = labeledMatch[1].trim();
        const short = body.split(/\s+[—–-]\s+|\s*:\s*/)[0]?.trim() || body;
        pushOption(short, body);
      }
    }
    if (options.length >= 2) return options.slice(0, 4);

    // 2. Inline "X vs Y" comparison
    const vsMatch = text.match(
      /\b([A-Za-z0-9][^.,;:\n]{2,36})\s+vs\.?\s+([A-Za-z0-9][^.,;:\n]{2,36})/i
    );
    if (vsMatch) {
      pushOption(vsMatch[1], vsMatch[1]);
      pushOption(vsMatch[2], vsMatch[2]);
    }
    return options.slice(0, 4);
  }

  // Extract concrete selectable options from the latest bot reply (falling back to decision summary)
  const suggestedChoices = $derived.by((): SuggestedOption[] => {
    if (!isDecision || cardResolved) return [];
    for (let i = replies.length - 1; i >= 0; i--) {
      const rep = replies[i];
      if (rep.sender_type === 'bot' && rep.content.trim()) {
        const fromBot = extractOptionsFromText(rep.content);
        if (fromBot.length > 0) return fromBot;
        break;
      }
    }
    const fromCard = extractOptionsFromText(cardBody);
    if (fromCard.length > 0) return fromCard;
    return [
      {
        label: 'Approve recommended approach',
        resolution: 'Approve recommended approach'
      }
    ];
  });

  function autoResizeReply() {
    if (!replyTextareaEl) return;
    replyTextareaEl.style.height = 'auto';
    const maxH = Math.max(260, Math.floor(window.innerHeight * 0.45));
    replyTextareaEl.style.height = Math.min(replyTextareaEl.scrollHeight, maxH) + 'px';
  }

  function handleReplyKeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (store.settings.send_with_cmd_enter) {
      if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        void submitReply();
      }
    } else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void submitReply();
    }
  }

  $effect(() => {
    const key = draftKey;
    if (key !== loadedDraftKey) {
      if (loadedDraftKey) {
        store.setDraft(loadedDraftKey, untrack(() => replyDraft));
      }
      loadedDraftKey = key;
      replyDraft = key ? untrack(() => store.getDraft(key)) : '';
      requestAnimationFrame(autoResizeReply);
    }
  });

  $effect(() => {
    const q = store.pendingChatQuote;
    if (!q || q.target !== 'card-focus') return;
    const next = appendQuoteToDraft(untrack(() => replyDraft), q.text);
    replyDraft = next;
    if (draftKey) store.setDraft(draftKey, next);
    store.consumePendingChatQuote(q.id);
    requestAnimationFrame(() => {
      autoResizeReply();
      replyTextareaEl?.focus();
      replyTextareaEl?.setSelectionRange(next.length, next.length);
    });
  });

  let scrollRaf: number | null = null;
  onDestroy(() => {
    if (scrollRaf !== null) cancelAnimationFrame(scrollRaf);
    if (loadedDraftKey) {
      store.setDraft(loadedDraftKey, replyDraft);
    }
  });

  $effect(() => {
    void replies.length;
    void streamingText;
    if (scrollEl && scrollRaf === null) {
      scrollRaf = requestAnimationFrame(() => {
        scrollRaf = null;
        if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
      });
    }
  });

  function setNavMode(mode: 'actions' | 'all') {
    if (!store.cardFocus) return;
    store.cardFocus = { ...store.cardFocus, navMode: mode };
  }

  function stepTo(target: CardNavItem | null) {
    if (!target || !focus) return;
    if (draftKey) {
      store.setDraft(draftKey, replyDraft);
    }
    void store.openCardFocus({
      kind: target.kind,
      id: target.id,
      threadId: target.threadId,
      scope: focus.scope,
      returnView: focus.returnView,
      navMode: focus.navMode,
      sideThreadId: target.sideThreadId
    });
  }

  async function submitReply(e?: SubmitEvent) {
    e?.preventDefault();
    const text = replyDraft.trim();
    if (!text || isStreaming) return;
    const key = draftKey;
    replyDraft = '';
    if (key) store.setDraft(key, '');
    if (replyTextareaEl) replyTextareaEl.style.height = 'auto';
    try {
      if (isDecision) {
        await store.sendDecisionMessage(text);
      } else {
        await store.sendSideThreadMessage(text);
      }
    } catch (err) {
      if (key) store.setDraft(key, text);
      if (draftKey === key && !replyDraft) {
        replyDraft = text;
        requestAnimationFrame(autoResizeReply);
      }
      throw err;
    }
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenUrl: (href, openExternal) => {
        if (openExternal) void store.openExternalUrl(href);
        else store.openUrlInViewer(href);
      }
    });
  }
</script>

<div class="card-focus-shell">
  <header class="cf-hdr">
    <div class="cf-hdr-left">
      <button type="button" class="back-btn" onclick={() => store.exitThreadSubView()}>
        <ArrowLeft size={14} />
        <span>{returnLabel}</span>
      </button>
      {#if thread}
        <button
          type="button"
          class="thread-tag-pill"
          onclick={() => store.selectThread(thread.id)}
          title="Open #{thread.slug}"
        >
          <Hash size={12} />
          <span>{cardThreadSlug}</span>
        </button>
      {/if}
    </div>

    <div class="cf-hdr-right">
      <div class="seg-toggle" role="group" aria-label="Card filter">
        <button
          type="button"
          class="seg-opt"
          class:active={navMode === 'actions'}
          onclick={() => setNavMode('actions')}
        >
          Actions only
        </button>
        <button
          type="button"
          class="seg-opt"
          class:active={navMode === 'all'}
          onclick={() => setNavMode('all')}
        >
          All cards
        </button>
      </div>

      <span class="nav-counter">
        Card {cardNavList.length > 0 ? navIndex + 1 : 1} of {Math.max(1, cardNavList.length)}
      </span>

      <div class="nav-arrows">
        <button
          type="button"
          class="nav-step-btn"
          disabled={!prevCard}
          onclick={() => stepTo(prevCard)}
        >
          <ChevronLeft size={14} />
          <span>Prev</span>
        </button>
        <button
          type="button"
          class="nav-step-btn primary"
          disabled={!nextCard}
          onclick={() => stepTo(nextCard)}
        >
          <span>Next card</span>
          <ChevronRight size={14} />
        </button>
      </div>
    </div>
  </header>

  <div class="cf-scroll" bind:this={scrollEl}>
    <SelectionCommentBar
      container={scrollEl}
      label="Quote in chat"
      icon="quote"
      onCommentSelection={(text) => store.quoteIntoChat('card-focus', text)}
    />
    <div class="cf-wrap">
      <div class="focus-card">
        <div class="big-card-head">
          <div class="big-actor">
            {#if cardBadgeKind === 'decision'}
              {#if cardResolved}
                <span class="status-inline">
                  <Check size={13} class="status-check" />
                  <span>Resolved</span>
                </span>
              {:else}
                <span class="status-inline">
                  <span class="status-dot" aria-hidden="true"></span>
                  <span>Open decision</span>
                </span>
              {/if}
              {#if isGrillDecision}
                <span class="grill-stage-label" title="Pre-spec grill question">
                  · Grill
                </span>
              {/if}
            {:else if cardBadgeKind === 'outcome'}
              <span class="status-inline">Summary</span>
            {:else}
              <span class="status-inline">Update</span>
            {/if}

            {#if cardAuthor.shape && cardAuthor.color}
              <BotAvatar shape={cardAuthor.shape} color={cardAuthor.color} size={20} />
            {/if}
            <span class="actor-name">{cardAuthor.name}</span>
            <span class="card-thread-chip">#{cardThreadSlug}</span>
          </div>
          {#if cardTime}
            <span class="msg-time">{cardTime}</span>
          {/if}
        </div>

        {#if cardTitle}
          <h2 class="focus-title selectable">{cardTitle}</h2>
        {/if}

        {#if cardBody}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="focus-body md-content selectable" onclick={handleMarkdownClick}>
            {@html renderThreadMarkdown(cardBody, knownBotNames)}
          </div>
        {/if}

        {#if cardResolved}
          <div class="resolved-action-banner">
            <div class="dec-resolved-line selectable">
              <Check size={14} class="status-check" />
              <span>Decision: <strong>{cardResolution || 'Resolved'}</strong></span>
            </div>
            {#if nextCard}
              <button
                type="button"
                class="next-action-cta"
                onclick={() => stepTo(nextCard)}
              >
                <span>Next</span>
                <ArrowRight size={12} />
              </button>
            {/if}
          </div>
        {/if}
      </div>

      <div class="slack-divider">
        <span>{replies.length} {replies.length === 1 ? 'reply' : 'replies'}</span>
        <span class="sd-line"></span>
      </div>

      <div class="focus-replies">
        {#each replies as rep (rep.id)}
          {@const isUser = rep.sender_type === 'user'}
          <div class="msg-row" class:is-user={isUser}>
            <div class="msg-col" class:is-user={isUser}>
              {#if !isUser}
                <div class="speaker-line">
                  <BotAvatar
                    shape={rep.sender_shape || 'hexagon'}
                    color={rep.sender_color || '#4d9bff'}
                    size={20}
                  />
                  <span class="tp-name">{rep.sender_name}</span>
                  <span class="tp-time">{formatClockTime(rep.created_at)}</span>
                </div>
              {/if}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="bubble selectable"
                class:user-bubble={isUser}
                class:bot-bubble={!isUser}
                onclick={handleMarkdownClick}
              >
                <div class="md-content">
                  {@html renderThreadMarkdown(rep.content, knownBotNames)}
                </div>
              </div>
            </div>
          </div>
        {/each}

        {#if replies.length === 0 && !isStreaming}
          <div class="tp-empty">
            {isDecision && !cardResolved
              ? 'No replies yet. Start a focused discussion or resolve directly below.'
              : 'No replies yet. Start a focused discussion below.'}
          </div>
        {/if}

        {#if isStreaming}
          <div class="msg-row live">
            <div class="msg-col">
              <div class="speaker-line" aria-label="Agent is working">
                <BotAvatar
                  shape={thinkingBot?.bot_shape || cardAuthor.shape || 'hexagon'}
                  color={thinkingBot?.bot_color || cardAuthor.color || '#4d9bff'}
                  size={20}
                  animate="think"
                />
                <span class="tp-name">{thinkingBot?.bot_name || cardAuthor.name}</span>
                <TypingDots size={4.5} color="var(--text-muted)" />
              </div>
              {#if cleanStreamingText}
                <div class="bubble bot-bubble selectable">
                  <div class="md-content">
                    {@html renderThreadMarkdown(cleanStreamingText, knownBotNames)}
                  </div>
                </div>
              {/if}
            </div>
          </div>
        {/if}
      </div>
    </div>
  </div>

  {#if isDecision && !cardResolved && suggestedChoices.length > 0 && liveDecision}
    <div class="focus-suggestions">
      <div class="focus-suggestions-inner">
        <span class="ts-label">Choose option to resolve</span>
        <div class="ts-chips">
          {#each suggestedChoices as choice (choice.label)}
            <button
              type="button"
              class="choice-chip"
              title="Click to select and resolve with this option"
              aria-label={`Resolve with option: ${choice.label}`}
              onclick={() => void store.resolveDecision(liveDecision.id, choice.resolution)}
            >
              <Check size={11} aria-hidden="true" />
              <span>{choice.label}</span>
            </button>
          {/each}
        </div>
      </div>
    </div>
  {/if}

  <form class="composer-wrap" onsubmit={submitReply}>
    <div class="composer-pill">
      <textarea
        bind:this={replyTextareaEl}
        rows="1"
        class="composer-input selectable"
        placeholder={isDecision ? 'Reply in this decision chat…' : 'Reply in this card…'}
        aria-label={isDecision ? 'Reply in this decision chat' : 'Reply in this card'}
        bind:value={replyDraft}
        oninput={() => {
          autoResizeReply();
          if (draftKey) store.setDraft(draftKey, replyDraft);
        }}
        onkeydown={handleReplyKeydown}
      ></textarea>
      {#if isStreaming && backingThread}
        <button
          type="button"
          class="stop-btn"
          onclick={() => store.stopStreaming(backingThread.id)}
          title="Stop generating"
        >
          <Square size={11} fill="currentColor" />
        </button>
      {:else}
        <button
          type="submit"
          class="send-btn"
          style:background={replyDraft.trim() ? threadSwatch.btnBg : undefined}
          style:color={replyDraft.trim() ? threadSwatch.textOnAccent : undefined}
          disabled={!replyDraft.trim()}
          aria-label="Send reply"
        >
          <Send size={14} />
        </button>
      {/if}
    </div>
  </form>
</div>

<style>
  .card-focus-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
  }

  .cf-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 22px 10px;
    background: var(--bg-chat);
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .cf-hdr-left,
  .cf-hdr-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .back-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .back-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .thread-tag-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 34px;
    padding: 0 12px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.14s ease, color 0.14s ease;
  }

  .thread-tag-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .seg-toggle {
    display: inline-flex;
    align-items: center;
    height: 34px;
    padding: 3px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .seg-opt {
    height: 26px;
    padding: 0 11px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 0.14s ease, color 0.14s ease;
  }

  .seg-opt:hover {
    color: var(--text-strong);
  }

  .seg-opt.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    font-weight: 600;
  }

  .nav-counter {
    font-size: 12px;
    color: var(--text-muted);
    font-weight: 500;
    padding: 0 4px;
  }

  .nav-arrows {
    display: inline-flex;
    gap: 6px;
  }

  .nav-step-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 34px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.14s ease, border-color 0.14s ease, filter 0.14s ease;
  }

  .nav-step-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .nav-step-btn.primary {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .nav-step-btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .nav-step-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .cf-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 24px 24px;
  }

  .cf-wrap {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .focus-card {
    padding: 4px 0 18px;
    border-radius: 0;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .big-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .big-actor {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .actor-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .card-thread-chip {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .msg-time {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .status-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .status-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #d99b26;
    flex-shrink: 0;
  }

  :global(.status-check) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .grill-stage-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .focus-title {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.35;
  }

  .focus-body {
    font-size: 14px;
    line-height: 1.55;
    color: var(--text-primary);
  }

  .resolved-action-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 12px 0 0;
    margin-top: 2px;
    background: transparent;
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .dec-resolved-line {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    color: var(--text-primary);
  }

  .next-action-cta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 13px;
    border-radius: 999px;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    transition: opacity 0.14s ease;
  }

  .next-action-cta:hover {
    opacity: 0.88;
  }

  .slack-divider {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    padding: 2px 0;
  }

  .sd-line {
    flex: 1;
    height: 1px;
    background: var(--border-subtle);
  }

  .focus-replies {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .msg-row {
    display: flex;
    justify-content: flex-start;
  }

  .msg-row.is-user {
    justify-content: flex-end;
  }

  .msg-col {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    max-width: 78%;
    min-width: 0;
    gap: 4px;
  }

  .msg-col.is-user {
    align-items: flex-end;
  }

  .speaker-line {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-left: 4px;
  }

  .tp-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tp-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .bubble {
    padding: 11px 16px;
    border-radius: 18px;
    font-size: 14.5px;
    line-height: 1.48;
    word-break: break-word;
    max-width: 100%;
  }

  .bot-bubble {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    border-radius: 20px;
    padding: 9px 15px;
  }

  .user-bubble :global(.md-content) {
    color: var(--text-primary);
  }

  .user-bubble :global(.md-content a) {
    color: var(--accent-color);
    text-decoration: underline;
  }

  .user-bubble :global(.md-content code) {
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .user-bubble :global(.md-content .mention-pill) {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .tp-empty {
    font-size: 13px;
    color: var(--text-muted);
    padding: 8px 0;
  }

  .focus-suggestions {
    padding: 8px 24px 0;
    flex-shrink: 0;
  }

  .focus-suggestions-inner {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ts-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .ts-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .choice-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 12px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .choice-chip:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .composer-wrap {
    padding: 10px 24px 16px;
    flex-shrink: 0;
  }

  .composer-pill {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    align-items: flex-end;
    gap: 8px;
    padding: 6px 7px 6px 16px;
    min-height: 46px;
    border-radius: 26px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    transition: border-color 0.15s ease;
  }

  .composer-pill:focus-within {
    border-color: var(--accent-border);
  }

  .composer-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    resize: none;
    font-family: inherit;
    color: var(--text-strong);
    font-size: 14px;
    line-height: 1.4;
    padding: 6px 0;
    max-height: 45vh;
    overflow-y: auto;
  }

  .send-btn,
  .stop-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--accent-color);
    color: #ffffff;
    flex-shrink: 0;
  }

  .send-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .stop-btn {
    background: rgba(239, 68, 68, 0.2);
    color: #ef4444;
    border: 1px solid rgba(239, 68, 68, 0.35);
  }

  :global(:root[data-theme="light"]) .back-btn,
  :global(:root[data-theme="light"]) .thread-tag-pill,
  :global(:root[data-theme="light"]) .seg-toggle,
  :global(:root[data-theme="light"]) .nav-step-btn {
    background: rgba(244, 244, 245, 0.92);
    border-color: rgba(0, 0, 0, 0.09);
  }

  :global(:root[data-theme="light"]) .nav-step-btn.primary {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }
</style>
