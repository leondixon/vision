<script lang="ts">
  import { ChevronRight } from 'lucide-svelte';
  import ToolStepList from '../ToolStepList.svelte';
  import Badge from '../ui/Badge.svelte';
  import { formatElapsedDuration } from '../../chatStreams';
  import { isFailedStatus, summarizeToolSteps } from '../../toolSteps';
  import { store } from '../../stores/app.svelte';
  import type { PlanEntry, ToolCallRecord } from '../../types';

  interface Props {
    toolCalls: ToolCallRecord[];
    /** Thoughts that belong in the panel (excludes ones lifted inline by 'thinking' mode). */
    thoughts: string[];
    planEntries: PlanEntry[];
    streaming: boolean;
    createdAt: string;
    turnStartedAt: string | null;
  }

  let { toolCalls, thoughts, planEntries, streaming, createdAt, turnStartedAt }: Props = $props();

  const uid = $props.id();
  const panelId = `msg-activity-${uid}`;

  // null = follow the transcript detail mode; a click pins the reader's choice for this message.
  let userOpen = $state<boolean | null>(null);
  let everOpened = $state(false);

  const detailMode = $derived(store.transcriptDetailMode);
  const hasDisclosure = $derived(toolCalls.length > 0 || thoughts.length > 0 || planEntries.length > 0);
  const open = $derived(userOpen ?? detailMode === 'verbose');
  // A detail-mode change (Ctrl+O) wins over an earlier manual toggle.
  $effect(() => {
    void detailMode;
    userOpen = null;
  });
  $effect(() => {
    if (open) everOpened = true;
  });

  const failedCount = $derived(toolCalls.filter((tc) => isFailedStatus(tc.status)).length);
  // The turn starts at the preceding user message; assistant created_at is when it was saved.
  const workedDuration = $derived.by(() => {
    if (streaming || !turnStartedAt) return null;
    const ms = Date.parse(createdAt) - Date.parse(turnStartedAt);
    if (!Number.isFinite(ms) || ms <= 0 || ms > 24 * 60 * 60 * 1000) return null;
    return formatElapsedDuration(ms);
  });
  const summary = $derived.by(() => {
    const lead = streaming ? 'Working' : workedDuration ? `Worked ${workedDuration}` : 'Worked';
    const parts: string[] = [lead];
    const steps = summarizeToolSteps(toolCalls);
    if (steps) parts.push(steps);
    if (toolCalls.length === 0 && thoughts.length > 0) parts.push('thoughts');
    if (planEntries.length > 0) {
      parts.push(`${planEntries.length}-step plan`);
    }
    return parts.join(' · ');
  });

  function statusClass(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done' || s === 'ok') return 'ok';
    if (isFailedStatus(s) || s === 'cancelled') return 'err';
    return 'pending';
  }

  function planStatusSymbol(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done') return '✓';
    if (s === 'in_progress' || s === 'running') return '◐';
    return '○';
  }
</script>

{#snippet triggerContent()}
  <ChevronRight size={12} class="activity-chevron" aria-hidden="true" />
  <span class="msg-activity-summary">{summary}</span>
  {#if failedCount > 0}
    <Badge tone="danger" pill>{failedCount} failed</Badge>
  {/if}
{/snippet}

{#if streaming}
  <!-- Live tally holds the slot the final "Worked …" disclosure will occupy. -->
  <div class="msg-activity">
    <span class="msg-activity-trigger live">
      {@render triggerContent()}
    </span>
  </div>
{:else if hasDisclosure}
  <div class="msg-activity">
    <button
      type="button"
      class="msg-activity-trigger"
      class:expanded={open}
      aria-expanded={open}
      aria-controls={panelId}
      onclick={() => (userOpen = !open)}
    >
      {@render triggerContent()}
    </button>
    <!-- Mounted on first open, then kept so collapsing animates too. -->
    <div class="disclosure" class:open>
      <div class="disclosure-inner" inert={!open}>
        <div id={panelId} class="msg-activity-panel" role="region" aria-label="Turn activity">
          <!-- Mount in the same commit as `.open` so the first expand animates from 0fr. -->
          {#if open || everOpened}
            {#if planEntries.length > 0}
              <ol class="activity-plan" aria-label="Plan">
                {#each planEntries as entry, i (i)}
                  <li class={`activity-plan-item ${statusClass(entry.status)}`}>
                    <span class="activity-plan-mark" aria-hidden="true">{planStatusSymbol(entry.status)}</span>
                    <span>{entry.content}</span>
                    <span class="sr-only">({entry.status.replace(/_/g, ' ')})</span>
                  </li>
                {/each}
              </ol>
            {/if}

            {#if toolCalls.length > 0}
              <ToolStepList {toolCalls} defaultOpen={detailMode === 'verbose'} />
            {/if}

            {#if thoughts.length > 0}
              <div class="activity-thoughts selectable">
                {#each thoughts as thought, i (i)}
                  <p class="activity-thought">{thought}</p>
                {/each}
              </div>
            {/if}
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  /* Mirrors StreamingStatusRow's live panel so finished turns read the same. */
  .msg-activity {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    /* No gap: the collapsed disclosure stays in flow, so spacing lives inside it. */
    gap: 0;
    min-width: 0;
    max-width: 100%;
  }

  .msg-activity-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    min-height: 24px;
    padding: 2px 6px 2px 2px;
    border: none;
    border-radius: 6px;
    background: transparent;
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text-secondary);
    cursor: pointer;
    text-align: left;
  }

  .msg-activity-trigger:not(.live):hover {
    color: var(--text-primary);
    background: var(--bg-surface-hover);
  }

  .msg-activity-trigger.live {
    cursor: default;
  }

  .msg-activity-trigger.live :global(.activity-chevron) {
    opacity: 0.4;
  }

  .msg-activity-trigger :global(.activity-chevron) {
    flex-shrink: 0;
    transition: transform var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-activity-trigger.expanded :global(.activity-chevron) {
    transform: rotate(90deg);
  }

  .msg-activity-summary {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .disclosure {
    align-self: stretch;
    display: grid;
    grid-template-rows: 0fr;
    min-width: 0;
    transition: grid-template-rows var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .disclosure.open {
    grid-template-rows: 1fr;
  }

  .disclosure-inner {
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    opacity: 0;
    transition: opacity var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .disclosure.open .disclosure-inner {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .disclosure,
    .disclosure-inner,
    .msg-activity-trigger :global(.activity-chevron) {
      transition: none;
    }
  }

  .msg-activity-panel {
    min-width: 0;
    max-width: 100%;
    margin: 6px 0 0 7px;
    padding: 4px 0 4px 12px;
    border-left: 1.5px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .activity-plan {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .activity-plan-item {
    display: flex;
    gap: 6px;
    align-items: baseline;
  }

  .activity-plan-item.ok {
    color: var(--text-muted);
  }

  .activity-plan-item.ok .activity-plan-mark {
    color: var(--success);
  }

  .activity-plan-mark {
    flex-shrink: 0;
    width: 12px;
    text-align: center;
    font-family: var(--font-mono);
  }

  .activity-thoughts {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.5;
  }

  .activity-thought {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
