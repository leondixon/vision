<script lang="ts">
  import { ChevronRight } from 'lucide-svelte';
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
  const cleanSummary = $derived(
    stripAcpActivityMarkers(summary).replace(/\s+/g, ' ').trim()
  );
  const isInProgress = $derived(normalizedStatus === 'in_progress');
  const isBlocked = $derived(normalizedStatus === 'blocked' || normalizedStatus === 'failed');
  const isCompleted = $derived(normalizedStatus === 'completed');

  const statusText = $derived(
    isInProgress ? 'working' : isBlocked ? 'blocked' : isCompleted ? 'completed' : 'status'
  );
  const ctaLabel = $derived(
    replyCount > 0 ? `${replyCount} ${replyCount === 1 ? 'reply' : 'replies'}` : 'Open'
  );
  const ariaLabel = $derived(
    `${senderName} (${statusText})${cleanSummary ? `: ${cleanSummary}` : ''} — ${ctaLabel}`
  );
</script>

{#snippet cardInner()}
  <span class="status-left">
    <span
      class="status-dot"
      class:is-progress={isInProgress}
      class:is-blocked={isBlocked}
      class:is-completed={isCompleted}
      aria-hidden="true"
    ></span>
    <span class="avatar-wrap" aria-hidden="true">
      <BotAvatar
        shape={senderShape || 'hexagon'}
        color={senderColor || '#4d9bff'}
        size={16}
        animate={isInProgress ? 'think' : 'none'}
      />
    </span>
    <span class="actor-name">{senderName}</span>
    {#if cleanSummary}
      <span class="status-summary selectable" title={cleanSummary}>{cleanSummary}</span>
    {/if}
  </span>

  <span class="status-right">
    {#if onOpenCard}
      <span class="status-cta">
        <span>{ctaLabel}</span>
        <ChevronRight size={13} />
      </span>
    {:else if timestamp}
      <span class="status-time">{timestamp}</span>
    {/if}
  </span>
{/snippet}

{#if onOpenCard}
  <div
    role="button"
    tabindex="0"
    class="status-card is-clickable"
    aria-label={ariaLabel}
    onclick={(e) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('button, a')) return;
      if (typeof window !== 'undefined' && window.getSelection()?.toString().trim()) return;
      onOpenCard?.();
    }}
    onkeydown={(e) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('button, a')) return;
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        onOpenCard?.();
      }
    }}
  >
    {@render cardInner()}
  </div>
{:else}
  <div class="status-card" role="status">
    {@render cardInner()}
  </div>
{/if}

<style>
  .status-card {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    transition: border-color 0.14s ease, background-color 0.14s ease;
  }

  .status-card.is-clickable {
    text-align: left;
    font: inherit;
    cursor: pointer;
  }

  .status-card.is-clickable:hover {
    border-color: var(--border-medium);
    background: var(--bg-surface-hover);
  }

  .status-card.is-clickable:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .status-left {
    min-width: 0;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .status-dot.is-progress {
    background: #3b82f6;
    animation: status-pulse 1.3s ease-in-out infinite;
  }

  .status-dot.is-completed {
    background: #22c55e;
  }

  .status-dot.is-blocked {
    background: #f59e0b;
  }

  @keyframes status-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.4;
      transform: scale(0.82);
    }
  }

  .avatar-wrap {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .actor-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .status-summary {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .status-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .status-cta {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    transition: color 0.14s ease;
  }

  .status-card.is-clickable:hover .status-cta {
    color: var(--text-strong);
  }

  .status-time {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }
</style>
