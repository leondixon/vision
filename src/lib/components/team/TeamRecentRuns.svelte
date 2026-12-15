<script lang="ts">
  import { ChevronRight } from 'lucide-svelte';
  import { formatAgo } from '../../teamDisplay';
  import type { TeamTrigger } from '../../teamTypes';
  import { Badge } from '../ui';
  import {
    TRIGGER_STATUS_LABELS,
    TRIGGER_STATUS_TONES,
    absoluteTime,
    runTimestamp,
    triggerSummary
  } from './teamPanelFormat';

  interface Props {
    runs: TeamTrigger[];
    activeRun: TeamTrigger | undefined;
    nowMs: number;
  }

  let { runs, activeRun, nowMs }: Props = $props();

  let open = $state(false);

  const failedCount = $derived(runs.filter((t) => t.status === 'failed').length);
</script>

<section class="runs-section" aria-labelledby="team-runs-heading">
  <h2 id="team-runs-heading" class="runs-heading">
    <button
      type="button"
      class="runs-toggle"
      aria-expanded={open}
      aria-controls={open ? 'team-runs-list' : undefined}
      onclick={() => (open = !open)}
    >
      <ChevronRight size={12} aria-hidden="true" class="runs-chevron" />
      <span>Recent runs</span>
      <span class="runs-count">{runs.length}</span>
      {#if activeRun}
        <Badge size="xs" pill tone={TRIGGER_STATUS_TONES[activeRun.status]}>
          {TRIGGER_STATUS_LABELS[activeRun.status]}
        </Badge>
      {:else if failedCount > 0}
        <Badge size="xs" pill tone="danger">{failedCount} failed</Badge>
      {/if}
    </button>
  </h2>
  {#if open}
    <ul id="team-runs-list" class="runs-list" role="list">
      {#each runs as run (run.id)}
        {@const at = runTimestamp(run)}
        <li class="run-row">
          <div class="run-main">
            <Badge size="xs" pill tone={TRIGGER_STATUS_TONES[run.status]}>
              {TRIGGER_STATUS_LABELS[run.status]}
            </Badge>
            <span class="run-summary" title={run.event}>{triggerSummary(run)}</span>
            <time class="run-time" datetime={at} title={absoluteTime(at)}>{formatAgo(at, nowMs)}</time>
          </div>
          {#if run.error}
            <p class="run-error">{run.error}</p>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .runs-section {
    border: 1px solid var(--border-subtle);
    border-radius: 9px;
    background: var(--bg-surface);
  }

  .runs-heading {
    margin: 0;
    font-size: inherit;
  }

  .runs-toggle {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 10px;
    border: none;
    border-radius: 9px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    text-align: left;
  }

  .runs-toggle:hover {
    color: var(--text-strong);
  }

  .runs-toggle:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .runs-toggle :global(.runs-chevron) {
    flex-shrink: 0;
    transition: transform 120ms ease;
  }

  .runs-toggle[aria-expanded='true'] :global(.runs-chevron) {
    transform: rotate(90deg);
  }

  .runs-count {
    font-weight: 500;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .runs-list {
    list-style: none;
    margin: 0;
    padding: 0 10px 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .run-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .run-main {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    font-size: 11.5px;
  }

  .run-summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-primary);
  }

  .run-time {
    flex-shrink: 0;
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .run-error {
    margin: 0;
    font-size: 11px;
    line-height: 1.4;
    color: var(--danger);
    white-space: pre-wrap;
    word-break: break-word;
  }

  @media (prefers-reduced-motion: reduce) {
    .runs-toggle :global(.runs-chevron) {
      transition: none;
    }
  }
</style>
