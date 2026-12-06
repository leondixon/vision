<script lang="ts">
  import { CheckCircle2, AlertTriangle, Info, MessageSquare, ArrowRight } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { stripAcpActivityMarkers } from '../markdown';

  interface Props {
    senderName: string;
    senderShape?: string | null;
    senderColor?: string | null;
    timestamp?: string;
    status?: string;
    summary: string;
    replyCount?: number;
    onOpenCard?: () => void;
  }

  let {
    senderName,
    senderShape = 'hexagon',
    senderColor = '#4d9bff',
    timestamp = '',
    status = 'completed',
    summary,
    replyCount = 0,
    onOpenCard
  }: Props = $props();

  const normalizedStatus = $derived(String(status || 'completed').toLowerCase());
  const cleanSummary = $derived(stripAcpActivityMarkers(summary));
  const isInProgress = $derived(normalizedStatus === 'in_progress');
  const isBlocked = $derived(normalizedStatus === 'blocked' || normalizedStatus === 'failed');
  const isCompleted = $derived(normalizedStatus === 'completed');
</script>

{#snippet cardInner()}
  <div class="status-header">
    <div class="status-actor">
      <BotAvatar
        shape={senderShape || 'hexagon'}
        color={senderColor || '#4d9bff'}
        size={22}
        animate={isInProgress ? 'think' : 'none'}
      />
      <span class="actor-name">{senderName}</span>
      {#if isInProgress}
        <span class="status-badge is-progress">
          <span class="pulse-dot" aria-hidden="true"></span>
          <span>Working</span>
        </span>
      {:else if isBlocked}
        <span class="status-badge is-blocked">
          <AlertTriangle size={11} />
          <span>Blocked</span>
        </span>
      {:else if isCompleted}
        <span class="status-badge is-completed">
          <CheckCircle2 size={11} />
          <span>Update</span>
        </span>
      {:else}
        <span class="status-badge is-neutral">
          <Info size={11} />
          <span>Status</span>
        </span>
      {/if}
    </div>

    {#if timestamp}
      <span class="status-time">{timestamp}</span>
    {/if}
  </div>

  {#if cleanSummary}
    <p class="status-summary">{cleanSummary}</p>
  {/if}

  {#if onOpenCard}
    <div class="status-reply-bar">
      <span class="srb-left">
        <MessageSquare size={12} />
        <span>
          {replyCount > 0
            ? `${replyCount} ${replyCount === 1 ? 'reply' : 'replies'}`
            : 'Discuss card'}
        </span>
      </span>
      <span class="srb-open">
        <span>Open card</span>
        <ArrowRight size={11} />
      </span>
    </div>
  {/if}
{/snippet}

{#if onOpenCard}
  <button
    type="button"
    class="status-card is-clickable"
    class:is-progress={isInProgress}
    class:is-blocked={isBlocked}
    onclick={() => onOpenCard?.()}
  >
    {@render cardInner()}
  </button>
{:else}
  <div
    class="status-card"
    class:is-progress={isInProgress}
    class:is-blocked={isBlocked}
  >
    {@render cardInner()}
  </div>
{/if}

<style>
  .status-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 13px 16px;
    border-radius: 18px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    transition: border-color 0.15s ease, background-color 0.15s ease;
  }

  .status-card.is-progress {
    border-color: rgba(245, 158, 11, 0.32);
    background: linear-gradient(180deg, rgba(245, 158, 11, 0.05), var(--bg-surface) 48%);
  }

  .status-card.is-blocked {
    border-color: rgba(239, 68, 68, 0.34);
    background: linear-gradient(180deg, rgba(239, 68, 68, 0.055), var(--bg-surface) 48%);
  }

  .status-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .status-actor {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .actor-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .status-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1.5px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .status-badge.is-progress {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.32);
  }

  .status-badge.is-completed {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.28);
  }

  .status-badge.is-blocked {
    color: #ef4444;
    background: rgba(239, 68, 68, 0.13);
    border: 1px solid rgba(239, 68, 68, 0.32);
  }

  .status-badge.is-neutral {
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .pulse-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #f59e0b;
    animation: status-pulse 1.3s ease-in-out infinite;
  }

  @keyframes status-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.4;
      transform: scale(0.8);
    }
  }

  .status-time {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .status-summary {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .status-card.is-clickable {
    width: 100%;
    text-align: left;
    font: inherit;
    cursor: pointer;
  }

  .status-card.is-clickable:hover {
    border-color: var(--border-medium);
    background: var(--bg-surface-hover);
  }

  .status-reply-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .srb-left,
  .srb-open {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .srb-open {
    color: var(--accent-color);
    font-weight: 600;
  }
</style>
