<script lang="ts">
  import {
    Check,
    ChevronRight,
    Layers,
    MessageSquare
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import {
    formatClockTime,
    handleMarkdownClickEvent,
    renderThreadMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
  import type { ActionCardItem } from '../types';

  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const openDecisions = $derived(store.openGlobalActionCards);
  const recentCards = $derived(
    store.globalActionCards.filter((c) => {
      if (c.kind === 'decision' && !c.resolved) return false;
      if (c.kind === 'status' && c.status !== 'blocked' && c.status !== 'failed') return false;
      return true;
    })
  );

  function openCard(item: ActionCardItem, navMode: 'actions' | 'all') {
    if (item.kind === 'decision' && item.decision_id) {
      void store.openCardFocus({
        kind: 'decision',
        id: item.decision_id,
        threadId: item.thread_id,
        scope: 'global',
        returnView: 'action_cards',
        navMode
      });
    } else if (item.message_id) {
      void store.openCardFocus({
        kind: 'message',
        id: item.message_id,
        threadId: item.thread_id,
        scope: 'global',
        returnView: 'action_cards',
        navMode,
        sideThreadId: item.side_thread_id
      });
    }
  }
  function handleCardMarkdownClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest('a, .code-copy-btn')) {
      e.stopPropagation();
      handleMarkdownClickEvent(e, {
        onCopyCode: (code) => store.copyText(code, 'Code copied'),
        onOpenUrl: (href, openExternal) => {
          if (openExternal) void store.openExternalUrl(href);
          else store.openUrlInViewer(href);
        }
      });
    }
  }
</script>

<section class="global-cards-shell">
  <header class="gc-hdr">
    <div class="gc-hdr-left">
      <span class="hash-badge"><Layers size={14} /></span>
      <h1 class="hdr-title">Action Cards</h1>
      <span class="hdr-sub">Decisions & big updates across all threads</span>
    </div>

    <div class="gc-hdr-right">
      {#if openDecisions.length > 0}
        <button
          type="button"
          class="start-review-btn"
          onclick={() => openCard(openDecisions[0], 'actions')}
        >
          <span>Start reviewing ({openDecisions.length})</span>
          <ChevronRight size={14} />
        </button>
      {/if}
    </div>
  </header>

  <div class="gc-scroll">
    <div class="gc-stream">
      {#if openDecisions.length === 0 && recentCards.length === 0}
        <div class="gc-empty">
          <Layers size={24} />
          <h3>All caught up</h3>
          <p>Decisions and milestone updates from your agent threads will appear here.</p>
        </div>
      {/if}

      {#if openDecisions.length > 0}
        <div class="ac-section-label">
          Needs your input ({openDecisions.length})
        </div>
        {#each openDecisions as item (item.id)}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <div
            class="decision-card clickable-card"
            role="button"
            tabindex="0"
            onclick={() => openCard(item, 'actions')}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                openCard(item, 'actions');
              }
            }}
          >
            <div class="card-head">
              <div class="card-actor">
                <span class="dec-dot" aria-hidden="true"></span>
                {#if item.sender_shape && item.sender_color}
                  <BotAvatar shape={item.sender_shape} color={item.sender_color} size={18} />
                {/if}
                <span class="actor-name">{item.sender_name}</span>
                <span class="thread-chip">#{item.thread_slug}</span>
              </div>
              <span class="msg-time">{formatClockTime(item.updated_at)}</span>
            </div>

            <div class="dec-title">{stripAcpActivityMarkers(item.title)}</div>
            {#if item.content}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="dec-summary md-content" onclick={handleCardMarkdownClick}>
                {@html renderThreadMarkdown(stripAcpActivityMarkers(item.content), knownBotNames)}
              </div>
            {/if}

            <div class="slack-reply-bar">
              <div class="srb-left">
                <MessageSquare size={12} />
                <span class="srb-count">
                  {item.reply_count > 0
                    ? `${item.reply_count} ${item.reply_count === 1 ? 'reply' : 'replies'}`
                    : 'No replies yet'}
                </span>
              </div>
              <span class="srb-cta">
                <span>Open</span>
                <ChevronRight size={13} />
              </span>
            </div>
          </div>
        {/each}
      {/if}

      {#if recentCards.length > 0}
        <div class="ac-section-label">
          Recent updates & resolved ({recentCards.length})
        </div>
        {#each recentCards as item (item.id)}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <div
            class="update-card clickable-card"
            class:is-outcome={item.kind === 'outcome' || item.resolved}
            role="button"
            tabindex="0"
            onclick={() => openCard(item, 'all')}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                openCard(item, 'all');
              }
            }}
          >
            <div class="card-head">
              <div class="card-actor">
                {#if item.resolved}
                  <Check size={13} class="resolved-check-icon" />
                {/if}
                {#if item.sender_shape && item.sender_color}
                  <BotAvatar shape={item.sender_shape} color={item.sender_color} size={18} />
                {/if}
                <span class="actor-name">{item.sender_name}</span>
                <span class="kind-label">
                  {item.resolved ? 'Resolved' : item.kind === 'outcome' ? 'Summary' : 'Update'}
                </span>
                <span class="thread-chip">#{item.thread_slug}</span>
              </div>
              <span class="msg-time">{formatClockTime(item.updated_at)}</span>
            </div>

            {#if item.title}
              <div class="update-title">{stripAcpActivityMarkers(item.title)}</div>
            {/if}
            {#if item.resolved && item.resolution}
              <p class="update-body">Answer: <strong>{stripAcpActivityMarkers(item.resolution)}</strong></p>
            {:else if item.kind === 'outcome' && item.content}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="update-body md-content outcome-md-preview" onclick={handleCardMarkdownClick}>
                {@html renderThreadMarkdown(stripAcpActivityMarkers(item.content), knownBotNames)}
              </div>
            {:else if item.content}
              <p class="update-body">{stripAcpActivityMarkers(item.content)}</p>
            {/if}

            <div class="slack-reply-bar">
              <div class="srb-left">
                <MessageSquare size={12} />
                <span class="srb-count">
                  {item.reply_count > 0
                    ? `${item.reply_count} ${item.reply_count === 1 ? 'reply' : 'replies'}`
                    : 'Discuss'}
                </span>
              </div>
              <span class="srb-cta">
                <span>Open</span>
                <ChevronRight size={13} />
              </span>
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </div>
</section>

<style>
  .global-cards-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
  }

  .gc-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 22px 10px;
    flex-shrink: 0;
    flex-wrap: wrap;
  }

  .gc-hdr-left,
  .gc-hdr-right {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .hash-badge {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .hdr-title {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .hdr-sub {
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .start-review-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 13px;
    border-radius: 999px;
    background: var(--text-strong);
    border: none;
    color: var(--bg-chat);
    font-size: 12.5px;
    font-weight: 600;
    transition: opacity 0.14s ease;
  }

  .start-review-btn:hover {
    opacity: 0.88;
  }

  .gc-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 24px 36px;
  }

  .gc-stream {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .gc-empty {
    text-align: center;
    padding: 48px 24px;
    margin-top: 24px;
    border-radius: 18px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .gc-empty h3 {
    margin: 0;
    color: var(--text-strong);
    font-size: 15px;
    font-weight: 600;
  }

  .gc-empty p {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
  }

  .ac-section-label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    margin: 12px 2px 0;
  }

  .decision-card,
  .update-card {
    padding: 14px 12px;
    border-radius: 10px;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 7px;
    transition: background 0.14s ease;
  }

  .clickable-card {
    cursor: pointer;
  }

  .clickable-card:hover {
    background: var(--bg-surface-hover);
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .card-actor {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .dec-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #d99b26;
    flex-shrink: 0;
  }

  :global(.resolved-check-icon) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .actor-name {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .kind-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .thread-chip {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .msg-time {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .dec-title,
  .update-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .dec-summary,
  .update-body {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .outcome-md-preview {
    max-height: 220px;
    overflow: hidden;
    color: var(--text-primary);
  }

  .outcome-md-preview :global(h1),
  .outcome-md-preview :global(h2),
  .outcome-md-preview :global(h3),
  .outcome-md-preview :global(h4) {
    font-size: 12.5px;
    margin: 8px 0 4px;
  }

  .outcome-md-preview :global(h1:first-child),
  .outcome-md-preview :global(h2:first-child),
  .outcome-md-preview :global(h3:first-child),
  .outcome-md-preview :global(h4:first-child) {
    margin-top: 0;
  }

  .outcome-md-preview :global(p) {
    margin: 0 0 6px;
  }

  .outcome-md-preview :global(ul),
  .outcome-md-preview :global(ol) {
    margin: 4px 0 6px;
    padding-left: 16px;
  }

  .outcome-md-preview :global(li) {
    margin: 2px 0;
  }

  .outcome-md-preview :global(:last-child) {
    margin-bottom: 0;
  }

  .slack-reply-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 4px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .srb-left,
  .srb-cta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .srb-count {
    color: var(--text-muted);
    font-weight: 500;
  }

  .srb-cta {
    color: var(--text-secondary);
    font-weight: 500;
    transition: color 0.14s ease;
  }

  .clickable-card:hover .srb-cta {
    color: var(--text-strong);
  }

  :global(:root[data-theme="light"]) .hash-badge {
    background: rgba(244, 244, 245, 0.92);
    border-color: rgba(0, 0, 0, 0.09);
  }
</style>
