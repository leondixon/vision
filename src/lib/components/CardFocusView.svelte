<script lang="ts">
  import {
    ArrowLeft,
    ArrowRight,
    AlertTriangle,
    CheckCircle2,
    ChevronLeft,
    ChevronRight,
    Hash,
    Send,
    Sparkles,
    Square
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import { store } from '../stores/app.svelte';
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
  let scrollEl: HTMLDivElement | undefined = $state();

  const focus = $derived(store.cardFocus);
  const thread = $derived(store.activeThread);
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
  const replies = $derived(
    isDecision ? store.decisionMessages : store.sideThreadMessages
  );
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

  // Extract concise suggested replies above composer for unresolved decision cards
  const suggestedChoices = $derived.by((): string[] => {
    if (!isDecision || cardResolved) return [];
    const summary = cardBody.trim();
    const vsMatch = summary.match(/\b([A-Za-z0-9][^.,;:\n]{2,36})\s+vs\.?\s+([A-Za-z0-9][^.,;:\n]{2,36})/i);
    const extracted: string[] = [];
    if (vsMatch) {
      extracted.push(vsMatch[1].trim(), vsMatch[2].trim());
    } else {
      extracted.push('Approve recommended approach', 'Hold — let’s discuss trade-offs first');
    }
    return extracted;
  });

  $effect(() => {
    void replies.length;
    void streamingText;
    if (scrollEl) {
      requestAnimationFrame(() => {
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
    replyDraft = '';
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
    replyDraft = '';
    if (isDecision) {
      await store.sendDecisionMessage(text);
    } else {
      await store.sendSideThreadMessage(text);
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
    <div class="cf-wrap">
      <div
        class="focus-card"
        class:is-decision={cardBadgeKind === 'decision' && !cardResolved}
        class:is-resolved={cardResolved}
        class:is-outcome={cardBadgeKind === 'outcome'}
      >
        <div class="big-card-head">
          <div class="big-actor">
            {#if cardBadgeKind === 'decision'}
              {#if cardResolved}
                <span class="dec-badge ok">
                  <CheckCircle2 size={12} />
                  <span>Resolved</span>
                </span>
              {:else}
                <span class="dec-badge warn">
                  <AlertTriangle size={12} />
                  <span>Needs your input</span>
                </span>
              {/if}
              {#if isGrillDecision}
                <span class="grill-stage-pill" title="Pre-spec grill question">
                  <Sparkles size={11} />
                  <span>Grill</span>
                </span>
              {/if}
            {:else if cardBadgeKind === 'outcome'}
              <span class="kind-pill outcome">
                <Sparkles size={11} />
                <span>Summary</span>
              </span>
            {:else}
              <span class="kind-pill">
                <CheckCircle2 size={11} />
                <span>Update</span>
              </span>
            {/if}

            {#if cardAuthor.shape && cardAuthor.color}
              <BotAvatar shape={cardAuthor.shape} color={cardAuthor.color} size={22} />
            {/if}
            <span class="actor-name">{cardAuthor.name}</span>
            <span class="card-thread-chip">#{cardThreadSlug}</span>
          </div>
          {#if cardTime}
            <span class="msg-time">{cardTime}</span>
          {/if}
        </div>

        {#if cardTitle}
          <h2 class="focus-title">{cardTitle}</h2>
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
            <div class="dec-resolved-line">
              <CheckCircle2 size={14} color="#22c55e" />
              <span>Your answer: <strong>{cardResolution || 'Resolved'}</strong></span>
            </div>
            {#if nextCard}
              <button
                type="button"
                class="next-action-cta"
                onclick={() => stepTo(nextCard)}
              >
                <span>Next card</span>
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
          <div class="tp-reply-row">
            {#if rep.sender_type === 'user'}
              <div class="user-av">{store.settings.user_initials}</div>
            {:else}
              <BotAvatar
                shape={rep.sender_shape || 'hexagon'}
                color={rep.sender_color || '#4d9bff'}
                size={28}
              />
            {/if}
            <div class="tp-reply-body">
              <div class="tp-reply-head">
                <span class="tp-name">{rep.sender_name}</span>
                <span class="tp-time">{formatClockTime(rep.created_at)}</span>
              </div>
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="tp-reply-text md-content selectable" onclick={handleMarkdownClick}>
                {@html renderThreadMarkdown(rep.content, knownBotNames)}
              </div>
              {#if rep.sender_type === 'user' && isDecision && !cardResolved && liveDecision}
                <button
                  type="button"
                  class="use-answer-btn"
                  onclick={() => store.resolveDecision(liveDecision.id, rep.content)}
                >
                  <CheckCircle2 size={11} />
                  <span>Use as answer & resolve</span>
                </button>
              {/if}
            </div>
          </div>
        {/each}

        {#if replies.length === 0 && !isStreaming}
          <div class="tp-empty">
            No replies yet. Start a focused discussion or resolve directly below.
          </div>
        {/if}

        {#if isStreaming}
          <div class="tp-reply-row live">
            <BotAvatar
              shape={thinkingBot?.bot_shape || cardAuthor.shape || 'hexagon'}
              color={thinkingBot?.bot_color || cardAuthor.color || '#4d9bff'}
              size={28}
              animate="think"
            />
            <div class="tp-reply-body">
              <div class="tp-reply-head">
                <span class="tp-name">{thinkingBot?.bot_name || cardAuthor.name}</span>
                <TypingDots size={4.5} color="#f59e0b" />
              </div>
              {#if cleanStreamingText}
                <div class="tp-reply-text md-content selectable">
                  {@html renderThreadMarkdown(cleanStreamingText, knownBotNames)}
                </div>
              {:else}
                <div class="live-dots-bubble" aria-label="Agent is working">
                  <TypingDots size={5.5} color="#f59e0b" />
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
        <span class="ts-label">Suggested replies</span>
        <div class="ts-chips">
          {#each suggestedChoices as choice}
            <button
              type="button"
              class="choice-chip"
              onclick={() => {
                if (choice.startsWith('Hold')) {
                  replyDraft = "Let's discuss the trade-offs before locking this in.";
                } else {
                  void store.resolveDecision(liveDecision.id, choice);
                }
              }}
            >
              {choice}
            </button>
          {/each}
        </div>
      </div>
    </div>
  {/if}

  <form class="composer-wrap" onsubmit={submitReply}>
    <div class="composer-pill">
      <input
        type="text"
        class="composer-input selectable"
        placeholder={isDecision ? 'Reply in this decision chat…' : 'Reply in this card…'}
        bind:value={replyDraft}
      />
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
    padding: 12px 22px;
    border-bottom: 1px solid var(--border-subtle);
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
    padding: 5px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-strong);
    font-size: 12.5px;
    font-weight: 600;
  }

  .back-btn:hover {
    border-color: rgba(255, 255, 255, 0.22);
  }

  .thread-tag-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
  }

  .seg-toggle {
    display: inline-flex;
    padding: 2px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .seg-opt {
    padding: 4px 10px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .seg-opt.active {
    background: var(--bg-active);
    color: var(--text-strong);
  }

  .nav-counter {
    font-size: 11.5px;
    color: var(--text-muted);
    font-weight: 500;
    padding: 0 4px;
  }

  .nav-arrows {
    display: inline-flex;
    gap: 5px;
  }

  .nav-step-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 600;
  }

  .nav-step-btn.primary {
    background: rgba(24, 132, 252, 0.16);
    border-color: rgba(24, 132, 252, 0.35);
    color: #7cc0ff;
  }

  .nav-step-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .cf-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 24px 24px;
  }

  .cf-wrap {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .focus-card {
    padding: 16px 18px;
    border-radius: 14px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .focus-card.is-decision {
    border-color: rgba(245, 158, 11, 0.38);
    border-left: 3px solid #f59e0b;
  }

  .focus-card.is-resolved {
    border-color: rgba(34, 197, 94, 0.32);
    border-left: 3px solid #22c55e;
  }

  .focus-card.is-outcome {
    border-color: rgba(16, 185, 129, 0.35);
    border-left: 3px solid #10b981;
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
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    background: rgba(255, 255, 255, 0.05);
    padding: 2px 7px;
    border-radius: 6px;
  }

  .msg-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .dec-badge,
  .kind-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .dec-badge.warn {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.32);
  }

  .dec-badge.ok,
  .kind-pill.outcome {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .kind-pill {
    color: var(--accent-color);
    background: rgba(24, 132, 252, 0.13);
    border: 1px solid rgba(24, 132, 252, 0.28);
  }

  .grill-stage-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: #c084fc;
    background: rgba(168, 85, 247, 0.14);
    border: 1px solid rgba(168, 85, 247, 0.32);
  }

  .focus-title {
    margin: 0;
    font-size: 16px;
    font-weight: 650;
    color: var(--text-strong);
    line-height: 1.35;
  }

  .focus-body {
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-primary);
  }

  .resolved-action-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 9px 12px;
    border-radius: 10px;
    background: rgba(34, 197, 94, 0.09);
    border: 1px solid rgba(34, 197, 94, 0.25);
    flex-wrap: wrap;
  }

  .dec-resolved-line {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
    color: var(--text-primary);
  }

  .next-action-cta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 8px;
    background: #22c55e;
    color: #07190e;
    font-size: 12px;
    font-weight: 700;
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
    gap: 14px;
  }

  .tp-reply-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .user-av {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: rgba(24, 132, 252, 0.22);
    color: #8cc4ff;
    font-size: 11px;
    font-weight: 700;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tp-reply-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .tp-reply-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .tp-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tp-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .tp-reply-text {
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--text-primary);
  }

  .live-dots-bubble {
    display: inline-flex;
    align-items: center;
    padding: 8px 12px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid rgba(245, 158, 11, 0.25);
    width: fit-content;
    margin-top: 2px;
  }

  .use-answer-btn {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-top: 2px;
    padding: 4px 9px;
    border-radius: 7px;
    background: rgba(34, 197, 94, 0.12);
    border: 1px solid rgba(34, 197, 94, 0.28);
    color: #4ade80;
    font-size: 11.5px;
    font-weight: 600;
  }

  .tp-empty {
    font-size: 12.5px;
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
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
  }

  .ts-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .choice-chip {
    padding: 5px 11px;
    border-radius: 999px;
    background: rgba(245, 158, 11, 0.11);
    border: 1px solid rgba(245, 158, 11, 0.3);
    color: #fbbf24;
    font-size: 12px;
    font-weight: 600;
  }

  .choice-chip:hover {
    background: rgba(245, 158, 11, 0.2);
  }

  .composer-wrap {
    padding: 12px 24px 18px;
    flex-shrink: 0;
  }

  .composer-pill {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px 8px 16px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .composer-input {
    flex: 1;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-primary);
    font-size: 13.5px;
  }

  .send-btn,
  .stop-btn {
    width: 30px;
    height: 30px;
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
    color: #f87171;
    border: 1px solid rgba(239, 68, 68, 0.35);
  }
</style>
