<script lang="ts">
  import { ChevronRight } from 'lucide-svelte';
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
  const isBlocked = $derived(status === 'blocked' || status === 'failed');

  const taskSummary = $derived(
    String(metadata?.task_summary ?? '').trim() || fallbackText.trim()
  );
  const outcomeSummary = $derived(
    String(metadata?.outcome_summary ?? '').trim()
  );
  const displaySummary = $derived(
    (!isInProgress && outcomeSummary ? outcomeSummary : taskSummary).replace(/\s+/g, ' ').trim()
  );

  const sourceMessageId = $derived(
    typeof metadata?.source_message_id === 'string' && metadata.source_message_id.trim()
      ? metadata.source_message_id.trim()
      : null
  );

  const hasRightActions = $derived(
    Boolean((sourceMessageId && onJumpToSource) || onOpenSideThread)
  );
</script>

<div class="handoff-card">
  <div class="handoff-left">
    <span
      class="status-dot"
      class:is-progress={isInProgress}
      class:is-completed={isCompleted}
      class:is-blocked={isBlocked}
      aria-hidden="true"
    ></span>

    <span class="handoff-trail">
      <span class="avatar-wrap" aria-hidden="true">
        <BotAvatar shape={fromBotShape} color={fromBotColor} size={16} />
      </span>
      <span class="bot-name">{fromBotName}</span>
      <span class="trail-arrow" aria-hidden="true">→</span>
      <span class="avatar-wrap" aria-hidden="true">
        <BotAvatar
          shape={toBotShape}
          color={toBotColor}
          size={16}
          animate={isInProgress ? 'think' : 'none'}
        />
      </span>
      <span class="bot-name">{toBotName}</span>
    </span>

    {#if displaySummary}
      <span class="handoff-summary selectable" title={displaySummary}>{displaySummary}</span>
    {/if}
  </div>

  {#if hasRightActions}
    <div class="handoff-right">
      {#if sourceMessageId && onJumpToSource}
        <button
          type="button"
          class="row-link"
          aria-label="View source message for handoff from {fromBotName} to {toBotName}"
          onclick={() => onJumpToSource?.(sourceMessageId)}
        >
          Source
        </button>
      {/if}

      {#if onOpenSideThread}
        <button
          type="button"
          class="row-link"
          aria-label="Open side thread for handoff from {fromBotName} to {toBotName}"
          onclick={() => onOpenSideThread?.()}
        >
          <span>Open</span>
          <ChevronRight size={13} />
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .handoff-card {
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

  .handoff-card:hover {
    border-color: var(--border-medium);
    background: var(--bg-surface-hover);
  }

  .handoff-left {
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
    animation: handoff-pulse 1.3s ease-in-out infinite;
  }

  .status-dot.is-completed {
    background: var(--text-strong);
  }

  .status-dot.is-blocked {
    background: #f59e0b;
  }

  @keyframes handoff-pulse {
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

  .handoff-trail {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .avatar-wrap {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .bot-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .trail-arrow {
    font-size: 12px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .handoff-summary {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .handoff-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .row-link {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .row-link:hover {
    color: var(--text-strong);
  }

  .row-link:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
    border-radius: 4px;
  }
</style>
