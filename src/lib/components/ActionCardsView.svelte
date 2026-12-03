<script lang="ts">
  import {
    AlertTriangle,
    CheckCircle2,
    ChevronRight,
    Layers,
    MessageSquare,
    Sparkles
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { formatClockTime, renderThreadMarkdown, stripAcpActivityMarkers } from '../markdown';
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
      {#if store.globalActionCards.length === 0}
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
                <span class="dec-badge warn">
                  <AlertTriangle size={12} />
                  <span>Needs your input</span>
                </span>
                {#if item.sender_shape && item.sender_color}
                  <BotAvatar shape={item.sender_shape} color={item.sender_color} size={18} />
                {/if}
                <span class="actor-name">{item.sender_name}</span>
                <span class="thread-chip">#{item.thread_slug}</span>
              </div>
              <span class="msg-time">{formatClockTime(item.updated_at)}</span>
            </div>

            <div class="dec-title">{item.title}</div>
            {#if item.content}
              <p class="dec-summary">{item.content}</p>
            {/if}

            <div class="slack-reply-bar">
              <div class="srb-left">
                <MessageSquare size={12} color="var(--accent-color)" />
                <span class="srb-count">
                  {item.reply_count > 0
                    ? `${item.reply_count} ${item.reply_count === 1 ? 'reply' : 'replies'}`
                    : 'Open card to answer'}
                </span>
              </div>
              <span class="srb-cta">
                <span>Open card</span>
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
                {#if item.sender_shape && item.sender_color}
                  <BotAvatar shape={item.sender_shape} color={item.sender_color} size={20} />
                {/if}
                <span class="actor-name">{item.sender_name}</span>
                {#if item.resolved}
                  <span class="dec-badge ok">
                    <CheckCircle2 size={11} />
                    <span>Resolved</span>
                  </span>
                {:else if item.kind === 'outcome'}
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
              <div class="update-body md-content outcome-md-preview">
                {@html renderThreadMarkdown(item.content, knownBotNames)}
              </div>
            {:else if item.content}
              <p class="update-body">{stripAcpActivityMarkers(item.content)}</p>
            {/if}

            <div class="slack-reply-bar">
              <div class="srb-left">
                <MessageSquare size={12} color="var(--text-muted)" />
                <span class="srb-count">
                  {item.reply_count > 0
                    ? `${item.reply_count} ${item.reply_count === 1 ? 'reply' : 'replies'}`
                    : 'Discuss in card'}
                </span>
              </div>
              <span class="srb-cta">
                <span>Open card</span>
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
    padding: 13px 22px;
    border-bottom: 1px solid var(--border-subtle);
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
    width: 26px;
    height: 26px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
  }

  .hdr-title {
    margin: 0;
    font-size: 15px;
    font-weight: 650;
    color: var(--text-strong);
  }

  .hdr-sub {
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .start-review-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 12px;
    border-radius: 9px;
    background: rgba(24, 132, 252, 0.18);
    border: 1px solid rgba(24, 132, 252, 0.36);
    color: #8cc4ff;
    font-size: 12.5px;
    font-weight: 650;
  }

  .gc-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 20px 24px 32px;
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
    padding: 56px 20px;
    color: var(--text-muted);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .gc-empty h3 {
    margin: 0;
    color: var(--text-strong);
    font-size: 15px;
  }

  .gc-empty p {
    margin: 0;
    font-size: 13px;
  }

  .ac-section-label {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    margin-top: 6px;
  }

  .decision-card,
  .update-card {
    padding: 13px 15px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition: border-color 0.12s ease, transform 0.1s ease;
  }

  .decision-card {
    border-color: rgba(245, 158, 11, 0.36);
    border-left: 3px solid #f59e0b;
  }

  .update-card.is-outcome {
    border-color: rgba(34, 197, 94, 0.28);
    border-left: 3px solid #22c55e;
  }

  .clickable-card {
    cursor: pointer;
  }

  .clickable-card:hover {
    border-color: rgba(255, 255, 255, 0.24);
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

  .actor-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .thread-chip {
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

  .dec-title,
  .update-title {
    font-size: 13.5px;
    font-weight: 650;
    color: var(--text-strong);
  }

  .dec-summary,
  .update-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.45;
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
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12px;
  }

  .srb-left,
  .srb-cta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .srb-count {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .srb-cta {
    color: var(--accent-color);
    font-weight: 600;
  }
</style>
