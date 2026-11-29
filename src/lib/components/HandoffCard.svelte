<script lang="ts">
  import { ArrowRight, CheckCircle2, AlertTriangle, CornerUpLeft, MessageSquare } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';

  interface Props {
    metadata: Record<string, any>;
    fallbackText?: string;
    onJumpToSource?: (msgId: string) => void;
    onOpenSideThread?: () => void;
  }

  let {
    metadata,
    fallbackText = '',
    onJumpToSource,
    onOpenSideThread
  }: Props = $props();

  const fromBotObj = $derived(
    metadata?.from_bot && typeof metadata.from_bot === 'object' ? metadata.from_bot : null
  );
  const toBotObj = $derived(
    metadata?.to_bot && typeof metadata.to_bot === 'object' ? metadata.to_bot : null
  );

  const fromBotShape = $derived(
    String(fromBotObj?.shape ?? metadata?.from_bot_shape ?? 'hexagon')
  );
  const fromBotColor = $derived(
    String(fromBotObj?.color ?? metadata?.from_bot_color ?? '#4d9bff')
  );
  const fromBotName = $derived(
    String(metadata?.from_bot_name ?? fromBotObj?.name ?? 'Assistant')
  );

  const toBotShape = $derived(
    String(toBotObj?.shape ?? metadata?.to_bot_shape ?? 'circle')
  );
  const toBotColor = $derived(
    String(toBotObj?.color ?? metadata?.to_bot_color ?? '#22c55e')
  );
  const toBotName = $derived(
    String(metadata?.to_bot_name ?? toBotObj?.name ?? 'Specialist')
  );

  const status = $derived(String(metadata?.status ?? 'completed').toLowerCase());
  const isInProgress = $derived(status === 'in_progress');
  const isCompleted = $derived(status === 'completed');
  const isBlocked = $derived(status === 'blocked');
  const isFailed = $derived(status === 'failed');

  const taskSummary = $derived(
    String(metadata?.task_summary ?? '').trim() || fallbackText.trim()
  );
  const outcomeSummary = $derived(
    String(metadata?.outcome_summary ?? '').trim()
  );
  const displaySummary = $derived(
    !isInProgress && outcomeSummary ? outcomeSummary : taskSummary
  );

  const sourceMessageId = $derived(
    typeof metadata?.source_message_id === 'string' && metadata.source_message_id.trim()
      ? metadata.source_message_id.trim()
      : null
  );

  const hasFooterActions = $derived(
    Boolean((sourceMessageId && onJumpToSource) || onOpenSideThread)
  );
</script>

<div class="handoff-card" class:is-active={isInProgress}>
  <div class="handoff-header">
    <div class="trail">
      <span class="bot-chip">
        <BotAvatar shape={fromBotShape} color={fromBotColor} size={20} />
        <span class="bot-name">{fromBotName}</span>
      </span>

      <span class="trail-arrow" aria-hidden="true">
        <ArrowRight size={14} />
      </span>

      <span class="bot-chip">
        <BotAvatar shape={toBotShape} color={toBotColor} size={20} />
        <span class="bot-name">{toBotName}</span>
      </span>
    </div>

    {#if isInProgress}
      <span class="status-badge is-progress">
        <span class="pulse-dot" aria-hidden="true"></span>
        <span>Working…</span>
      </span>
    {:else if isCompleted}
      <span class="status-badge is-completed">
        <CheckCircle2 size={13} />
        <span>Done</span>
      </span>
    {:else if isBlocked}
      <span class="status-badge is-blocked">
        <AlertTriangle size={12} />
        <span>Needs input</span>
      </span>
    {:else if isFailed}
      <span class="status-badge is-failed">
        <AlertTriangle size={12} />
        <span>Failed</span>
      </span>
    {:else}
      <span class="status-badge is-neutral">
        <span>{status}</span>
      </span>
    {/if}
  </div>

  {#if displaySummary}
    <p class="handoff-summary">{displaySummary}</p>
  {/if}

  {#if hasFooterActions}
    <div class="handoff-footer">
      {#if sourceMessageId && onJumpToSource}
        <button
          type="button"
          class="action-btn"
          onclick={() => onJumpToSource?.(sourceMessageId)}
        >
          <CornerUpLeft size={12} />
          <span>View source</span>
        </button>
      {/if}

      {#if onOpenSideThread}
        <button
          type="button"
          class="action-btn is-accent"
          onclick={() => onOpenSideThread?.()}
        >
          <MessageSquare size={12} />
          <span>Open side thread</span>
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .handoff-card {
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 11px 13px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    transition: border-color 0.15s ease, background-color 0.15s ease;
  }

  .handoff-card.is-active {
    border-color: rgba(245, 158, 11, 0.32);
  }

  .handoff-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .trail {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    flex-wrap: wrap;
  }

  .bot-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .bot-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .trail-arrow {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .status-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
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
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .status-badge.is-blocked {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.32);
  }

  .status-badge.is-failed {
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
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #f59e0b;
    animation: handoff-pulse 1.3s ease-in-out infinite;
  }

  @keyframes handoff-pulse {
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

  .handoff-summary {
    margin: 0;
    font-size: 13px;
    line-height: 1.46;
    color: var(--text-primary);
  }

  .handoff-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .action-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color 0.14s ease,
      border-color 0.14s ease,
      color 0.14s ease;
  }

  .action-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .action-btn.is-accent {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
    font-weight: 600;
  }

  .action-btn.is-accent:hover {
    border-color: var(--accent-color);
    color: var(--accent-color);
  }
</style>
