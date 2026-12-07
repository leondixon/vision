<script lang="ts">
  import { untrack } from 'svelte';
  import { MessageSquare, ArrowRight, Check, X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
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
      store.setDraft(`dec-resolve:${decisionId}`, '');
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
      <span class="status-inline">
        {#if isResolved}
          <Check size={12} class="status-check" />
          <span class="status-text">Resolved</span>
        {:else}
          <span class="status-dot" aria-hidden="true"></span>
          <span class="status-text">Decision</span>
        {/if}
      </span>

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

  <div class="decision-title selectable">{title}</div>

  {#if isResolved && resolution}
    <p class="decision-resolution selectable">{resolution}</p>
  {:else if summary}
    <p class="decision-summary selectable">{summary}</p>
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
        <span>{isResolved ? 'View' : 'Review'}</span>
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
        oninput={() => {
          if (decisionId) store.setDraft(`dec-resolve:${decisionId}`, resolutionDraft);
        }}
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
          onclick={() => {
            resolvingOpen = true;
            if (decisionId) {
              resolutionDraft = untrack(() => store.getDraft(`dec-resolve:${decisionId}`));
            }
          }}
        >
          <Check size={12} />
          <span>Resolve</span>
        </button>
      {/if}
    </div>
  {/if}
{/snippet}

{#if onOpenCard}
  <div
    role="button"
    tabindex="0"
    class="decision-card is-clickable"
    class:is-resolved={isResolved}
    onclick={(e) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('button, a, input, textarea')) return;
      if (typeof window !== 'undefined' && window.getSelection()?.toString().trim()) return;
      onOpenCard?.();
    }}
    onkeydown={(e) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('button, a, input, textarea')) return;
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        onOpenCard?.();
      }
    }}
  >
    {@render decisionCardContent()}
  </div>
{:else}
  <div class="decision-card" class:is-resolved={isResolved}>
    {@render decisionCardContent()}
  </div>
{/if}

<style>
  .decision-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 11px 14px;
    border-radius: 0;
    background: var(--glass-card-bg);
    border: 1px solid var(--border-subtle);
    border-left: 2px solid var(--text-strong);
    color: var(--text-primary);
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .decision-card.is-resolved {
    gap: 4px;
    padding: 6px 2px 6px 12px;
    border-radius: 0;
    background: transparent;
    border: none;
    border-left: 2px solid var(--border-medium);
  }

  .decision-card.is-clickable {
    width: 100%;
    text-align: left;
    font: inherit;
    cursor: pointer;
  }

  .decision-card.is-clickable:hover {
    background: var(--glass-card-hover);
    border-color: var(--border-medium);
    border-left-color: var(--text-strong);
  }

  .decision-card.is-resolved.is-clickable:hover {
    background: transparent;
    border-left-color: var(--text-secondary);
  }

  .decision-card-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 4px;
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
    color: var(--text-secondary);
    font-weight: 500;
    transition: color 0.14s ease;
  }

  .decision-card.is-clickable:hover .dcb-open {
    color: var(--text-strong);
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

  .status-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #d99b26;
    flex-shrink: 0;
  }

  :global(.status-check) {
    color: var(--text-muted);
  }

  .status-text {
    color: var(--text-muted);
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
    color: var(--text-secondary);
  }

  .decision-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 4px;
    flex-wrap: wrap;
  }

  .discuss-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: border-color 0.14s ease, background-color 0.14s ease, color 0.14s ease;
  }

  .discuss-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .discuss-btn.is-secondary {
    color: var(--text-secondary);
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
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .resolve-toggle-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .resolve-toggle-btn:hover {
    opacity: 0.88;
  }

  .quick-resolve-form {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 6px;
  }

  .resolve-input {
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .resolve-input:focus {
    border-color: var(--border-medium);
  }

  .confirm-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 30px;
    padding: 0 13px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .confirm-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .cancel-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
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
