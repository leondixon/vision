<script lang="ts">
  import { CheckCircle2, Circle, MinusCircle, XCircle } from 'lucide-svelte';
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

  const statuses = $derived(entries.map((e) => normalizeStatus(e.status)));
  const doneCount = $derived(statuses.filter((s) => s === 'completed' || s === 'skipped').length);
  const failedCount = $derived(statuses.filter((s) => s === 'failed').length);

  // Announce only progress transitions; re-reading the whole plan on every update spams screen readers.
  let announcement = $state('');
  let lastDone: number | null = null;
  let lastFailed: number | null = null;
  $effect(() => {
    const done = doneCount;
    const failed = failedCount;
    const total = entries.length;
    if (!live || lastDone === null || lastFailed === null) {
      lastDone = done;
      lastFailed = failed;
      return;
    }
    if (failed > lastFailed) {
      announcement = `Step failed (${failed} failed of ${total})`;
    } else if (done > lastDone) {
      announcement = done >= total ? 'Plan complete' : `Step ${done} of ${total} complete`;
    }
    lastDone = done;
    lastFailed = failed;
  });
</script>

<span class="sr-only" aria-live="polite" aria-atomic="true">{announcement}</span>

{#if entries.length > 0}
  <div class="plan-status" role="group" aria-label={`Task breakdown, ${doneCount} of ${entries.length} done`}>
    <ol class="plan-list">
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
              <span class="plan-half">◐</span>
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
  </div>
{/if}

<style>
  .plan-status {
    padding: 4px 0 2px;
    font-size: 12.5px;
    min-width: 0;
    max-width: 100%;
  }

  .plan-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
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
    color: var(--success);
  }

  .plan-item.is-completed .plan-content {
    color: var(--text-secondary);
  }

  /* Static emphasis: the streaming status row is the surface's single animated busy indicator. */
  .plan-item.is-in_progress .plan-icon {
    color: var(--accent-text);
  }

  .plan-half {
    width: 13px;
    height: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    font-weight: 700;
    line-height: 1;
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
    overflow-wrap: anywhere;
  }

  .plan-priority {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-text);
    margin-top: 1px;
  }
</style>
