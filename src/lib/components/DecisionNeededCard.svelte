<script lang="ts">
  import { CircleDot, CheckCircle2, MessageSquare, ArrowRight, Check, X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import type { ThreadDecision } from '../types';

  interface Props {
    metadata: Record<string, any>;
    fallbackTitle?: string;
    senderName?: string;
    senderShape?: string | null;
    senderColor?: string | null;
    timestamp?: string;
    liveDecision?: ThreadDecision | null;
    replyCount?: number;
    onOpenCard?: () => void;
    onDiscuss?: (decisionId: string) => void;
    onResolve?: (decisionId: string, resolution: string) => Promise<unknown> | void;
  }

  let {
    metadata,
    fallbackTitle = 'Decision',
    senderName = '',
    senderShape = 'hexagon',
    senderColor = '#4d9bff',
    timestamp = '',
    liveDecision = null,
    replyCount,
    onOpenCard,
    onDiscuss,
    onResolve
  }: Props = $props();

  let resolvingOpen = $state(false);
  let resolutionDraft = $state('');
  let resolvingBusy = $state(false);

  const decisionId = $derived(
    String(liveDecision?.id ?? metadata?.decision_id ?? '').trim()
  );
  const title = $derived(
    String(liveDecision?.title ?? metadata?.decision_title ?? metadata?.title ?? fallbackTitle).trim()
  );
  const summary = $derived(
    String(liveDecision?.summary ?? metadata?.summary ?? '').trim()
  );
  const status = $derived(
    String(liveDecision?.status ?? metadata?.status ?? 'open').toLowerCase()
  );
  const resolution = $derived(
    String(liveDecision?.resolution ?? metadata?.resolution ?? '').trim()
  );
  const messageCount = $derived(replyCount ?? liveDecision?.message_count ?? 0);
  const isResolved = $derived(status === 'resolved');

  async function submitResolve(e?: SubmitEvent) {
    e?.preventDefault();
    if (!decisionId || resolvingBusy || !onResolve) return;
    resolvingBusy = true;
    try {
      await onResolve(decisionId, resolutionDraft.trim() || 'Resolved');
      resolvingOpen = false;
      resolutionDraft = '';
    } finally {
      resolvingBusy = false;
    }
  }
</script>

{#snippet decisionCardContent()}
  <div class="decision-head">
    <div class="head-left">
      {#if isResolved}
        <span class="state-badge is-resolved">
          <CheckCircle2 size={12} />
          <span>Resolved</span>
        </span>
      {:else}
        <span class="state-badge is-open">
          <CircleDot size={12} />
          <span>Decision needed</span>
        </span>
      {/if}

      {#if senderName}
        <span class="raised-by">
          <BotAvatar
            shape={senderShape || 'hexagon'}
            color={senderColor || '#4d9bff'}
            size={16}
          />
          <span>{senderName}</span>
        </span>
      {/if}
    </div>

    {#if timestamp}
      <span class="decision-time">{timestamp}</span>
    {/if}
  </div>

  <div class="decision-title">{title}</div>

  {#if isResolved && resolution}
    <p class="decision-resolution">{resolution}</p>
  {:else if summary}
    <p class="decision-summary">{summary}</p>
  {/if}

  {#if onOpenCard}
    <div class="decision-card-bar">
      <span class="dcb-left">
        <MessageSquare size={12} />
        <span>
          {messageCount > 0
            ? `${messageCount} ${messageCount === 1 ? 'reply' : 'replies'}`
            : isResolved
              ? 'View resolution'
              : 'Open & decide'}
        </span>
      </span>
      <span class="dcb-open">
        <span>{isResolved ? 'View card' : 'Review'}</span>
        <ArrowRight size={12} />
      </span>
    </div>
  {:else if !isResolved && resolvingOpen}
    <form class="quick-resolve-form" onsubmit={submitResolve}>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        type="text"
        class="resolve-input selectable"
        autofocus
        placeholder="Record your decision (optional)…"
        bind:value={resolutionDraft}
        disabled={resolvingBusy}
        onkeydown={(e) => {
          if (e.key === 'Escape') {
            e.stopPropagation();
            resolvingOpen = false;
          }
        }}
      />
      <button
        type="submit"
        class="confirm-btn"
        disabled={resolvingBusy}
      >
        <Check size={12} />
        <span>{resolvingBusy ? 'Saving…' : 'Confirm'}</span>
      </button>
      <button
        type="button"
        class="cancel-btn"
        disabled={resolvingBusy}
        onclick={() => (resolvingOpen = false)}
        aria-label="Cancel"
      >
        <X size={12} />
      </button>
    </form>
  {:else if decisionId}
    <div class="decision-footer">
      <button
        type="button"
        class="discuss-btn"
        class:is-secondary={isResolved}
        onclick={() => onDiscuss?.(decisionId)}
      >
        <MessageSquare size={13} />
        <span>{isResolved ? 'View thread' : 'Discuss in thread'}</span>
        {#if messageCount > 0}
          <span class="count-pill">{messageCount}</span>
        {/if}
        {#if !isResolved}
          <ArrowRight size={12} />
        {/if}
      </button>

      {#if !isResolved && onResolve}
        <button
          type="button"
          class="resolve-toggle-btn"
          onclick={() => (resolvingOpen = true)}
        >
          <CheckCircle2 size={12} />
          <span>Resolve</span>
        </button>
      {/if}
    </div>
  {/if}
{/snippet}

{#if onOpenCard}
  <button
    type="button"
    class="decision-card is-clickable"
    class:is-resolved={isResolved}
    onclick={() => onOpenCard?.()}
  >
    {@render decisionCardContent()}
  </button>
{:else}
  <div class="decision-card" class:is-resolved={isResolved}>
    {@render decisionCardContent()}
  </div>
{/if}

<style>
  .decision-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid rgba(245, 158, 11, 0.36);
    border-left: 3px solid #f59e0b;
    color: var(--text-primary);
    transition: border-color 0.15s ease, background-color 0.15s ease;
  }

  .decision-card.is-resolved {
    border-color: rgba(34, 197, 94, 0.28);
    border-left-color: #22c55e;
  }

  .decision-card.is-clickable {
    width: 100%;
    text-align: left;
    font: inherit;
    cursor: pointer;
  }

  .decision-card.is-clickable:hover {
    background: var(--bg-surface-hover);
    border-color: rgba(245, 158, 11, 0.56);
  }

  .decision-card.is-clickable.is-resolved:hover {
    border-color: rgba(34, 197, 94, 0.48);
  }

  .decision-card-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 7px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .dcb-left,
  .dcb-open {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .dcb-open {
    color: #f59e0b;
    font-weight: 600;
  }

  .decision-card.is-resolved .dcb-open {
    color: #22c55e;
  }

  .decision-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .head-left {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .state-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }

  .state-badge.is-open {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.32);
  }

  .state-badge.is-resolved {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .raised-by {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .decision-time {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .decision-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .decision-summary {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.46;
    color: var(--text-secondary);
  }

  .decision-resolution {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: #22c55e;
  }

  .decision-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .discuss-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 11px;
    border-radius: 8px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: filter 0.14s ease, border-color 0.14s ease, background-color 0.14s ease;
  }

  .discuss-btn:hover {
    filter: brightness(1.08);
    border-color: var(--accent-color);
  }

  .discuss-btn.is-secondary {
    background: var(--bg-composer);
    border-color: var(--border-subtle);
    color: var(--text-secondary);
    font-weight: 500;
  }

  .discuss-btn.is-secondary:hover {
    filter: none;
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .count-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 5px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--accent-color);
    color: #ffffff;
  }

  .discuss-btn.is-secondary .count-pill {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .resolve-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .resolve-toggle-btn:hover {
    background: var(--bg-surface-hover);
    border-color: rgba(34, 197, 94, 0.4);
    color: #22c55e;
  }

  .quick-resolve-form {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .resolve-input {
    flex: 1;
    min-width: 0;
    padding: 6px 9px;
    border-radius: 8px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .resolve-input:focus {
    border-color: var(--accent-color);
  }

  .confirm-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid rgba(34, 197, 94, 0.36);
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .confirm-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .cancel-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    flex-shrink: 0;
  }

  .cancel-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }
</style>
