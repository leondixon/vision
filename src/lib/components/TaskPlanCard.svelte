<script lang="ts">
  import { CheckCircle2, Circle, ListChecks, Loader2, MinusCircle, XCircle } from 'lucide-svelte';
  import type { PlanEntry } from '../types';

  interface Props {
    entries: PlanEntry[];
    live?: boolean;
  }

  let { entries, live = false }: Props = $props();

  function normalizeStatus(raw: string): 'completed' | 'in_progress' | 'failed' | 'skipped' | 'pending' {
    const s = (raw || '').toLowerCase();
    if (s === 'completed' || s === 'complete' || s === 'done' || s === 'ok') return 'completed';
    if (s === 'in_progress' || s === 'in-progress' || s === 'running' || s === 'active') {
      return 'in_progress';
    }
    if (s === 'failed' || s === 'error') return 'failed';
    if (s === 'skipped' || s === 'cancelled' || s === 'canceled') return 'skipped';
    return 'pending';
  }

  function statusLabel(status: ReturnType<typeof normalizeStatus>): string {
    switch (status) {
      case 'completed':
        return 'Completed';
      case 'in_progress':
        return 'In progress';
      case 'failed':
        return 'Failed';
      case 'skipped':
        return 'Skipped';
      default:
        return 'Pending';
    }
  }

  const completedCount = $derived(
    entries.filter((e) => normalizeStatus(e.status) === 'completed').length
  );

  const progressPct = $derived(
    entries.length > 0 ? Math.round((completedCount / entries.length) * 100) : 0
  );
</script>

{#if entries.length > 0}
  <details class="plan-card" class:live open aria-label="Task breakdown">
    <summary class="plan-summary">
      <ListChecks size={13} aria-hidden="true" />
      <span class="plan-heading">Task breakdown</span>
      <span
        class="plan-count"
        aria-label={`${completedCount} of ${entries.length} tasks completed`}
      >
        {completedCount}/{entries.length}
      </span>
    </summary>

    <div
      class="plan-progress-track"
      role="progressbar"
      aria-label="Task completion progress"
      aria-valuemin={0}
      aria-valuemax={entries.length}
      aria-valuenow={completedCount}
    >
      <div class="plan-progress-fill" style:width={`${progressPct}%`}></div>
    </div>

    <ol class="plan-list" aria-live={live ? 'polite' : 'off'}>
      {#each entries as entry, idx (idx)}
        {@const st = normalizeStatus(entry.status)}
        <li
          class={`plan-item is-${st}`}
          aria-label={`${statusLabel(st)}: ${entry.content}`}
        >
          <span class="plan-icon" aria-hidden="true">
            {#if st === 'completed'}
              <CheckCircle2 size={13} />
            {:else if st === 'in_progress'}
              <Loader2 size={13} class="plan-spin" />
            {:else if st === 'failed'}
              <XCircle size={13} />
            {:else if st === 'skipped'}
              <MinusCircle size={13} />
            {:else}
              <Circle size={13} />
            {/if}
          </span>
          <span class="plan-content selectable">{entry.content}</span>
          {#if entry.priority === 'high'}
            <span class="plan-priority" title="High priority">high</span>
          {/if}
        </li>
      {/each}
    </ol>
  </details>
{/if}

<style>
  .plan-card {
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-surface);
    padding: 8px 11px;
    font-size: 12.5px;
  }

  .plan-card.live {
    border-color: var(--accent-border);
  }

  .plan-summary {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    color: var(--text-secondary);
    font-weight: 600;
    font-size: 12px;
    list-style: none;
    user-select: none;
  }

  .plan-summary::-webkit-details-marker {
    display: none;
  }

  .plan-heading {
    color: var(--text-primary);
  }

  .plan-count {
    margin-left: auto;
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .plan-progress-track {
    margin-top: 7px;
    height: 3px;
    border-radius: 999px;
    background: var(--border-subtle);
    overflow: hidden;
  }

  .plan-progress-fill {
    height: 100%;
    border-radius: 999px;
    background: var(--accent-color);
    transition: width 0.2s ease;
  }

  .plan-list {
    margin: 8px 0 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .plan-item {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    line-height: 1.4;
    color: var(--text-primary);
  }

  .plan-icon {
    flex-shrink: 0;
    margin-top: 2px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .plan-item.is-completed .plan-icon {
    color: #22c55e;
  }

  .plan-item.is-completed .plan-content {
    color: var(--text-secondary);
  }

  .plan-item.is-in_progress .plan-icon {
    color: var(--accent-color);
  }

  .plan-item.is-in_progress .plan-content {
    color: var(--text-strong);
    font-weight: 500;
  }

  .plan-item.is-failed .plan-icon {
    color: var(--danger);
  }

  .plan-item.is-failed .plan-content {
    color: var(--danger);
  }

  .plan-item.is-skipped .plan-content {
    color: var(--text-muted);
    text-decoration: line-through;
  }

  .plan-content {
    flex: 1;
    min-width: 0;
    word-break: break-word;
  }

  .plan-priority {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    margin-top: 1px;
  }

  .plan-icon :global(.plan-spin) {
    animation: plan-spin 1.1s linear infinite;
  }

  @keyframes plan-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
