<script lang="ts">
  import { ChevronRight, Wrench } from 'lucide-svelte';
  import GitDiffView from './GitDiffView.svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import { formatElapsedDuration } from '../chatStreams';
  import { isUnifiedDiff } from '../diff';
  import type { ToolCallRecord } from '../types';

  interface Props {
    label: string;
    startedAt: number;
    toolCalls?: ToolCallRecord[];
    thoughts?: string[];
    /** Running session paused on a permission/approval: show the broken cog. */
    hasPendingInput?: boolean;
    /** While blocked, the trigger takes the user to the pending card instead of toggling details. */
    onJumpToPending?: () => void;
  }

  let {
    label,
    startedAt,
    toolCalls = [],
    thoughts = [],
    hasPendingInput = false,
    onJumpToPending
  }: Props = $props();

  let expanded = $state(false);
  let now = $state(Date.now());
  const detailsId = `live-status-details-${Math.random().toString(36).slice(2, 9)}`;

  $effect(() => {
    void startedAt;
    now = Date.now();
    const timer = setInterval(() => {
      now = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });

  const elapsedText = $derived(formatElapsedDuration(Math.max(0, now - startedAt)));
  const hasActivity = $derived(toolCalls.length > 0 || thoughts.length > 0);
  const displayLabel = $derived(hasPendingInput ? 'Waiting for your input' : label);
  const jumpsToPending = $derived(hasPendingInput && !!onJumpToPending);

  // Announce only settled label transitions: tool status can flip several times a second.
  let announcement = $state('');
  $effect(() => {
    const next = displayLabel;
    const handle = setTimeout(() => {
      announcement = next;
    }, 1200);
    return () => clearTimeout(handle);
  });

  function handleTriggerClick() {
    if (jumpsToPending) {
      onJumpToPending?.();
      return;
    }
    expanded = !expanded;
  }

  function formatJson(val: unknown): string {
    if (typeof val === 'string') return val;
    try {
      return JSON.stringify(val, null, 2);
    } catch {
      return String(val);
    }
  }

  function statusClass(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done' || s === 'ok') return 'ok';
    if (s === 'failed' || s === 'error' || s === 'cancelled') return 'err';
    return 'pending';
  }
</script>

<div class="live-status">
  <span class="sr-only" aria-live="polite" aria-atomic="true">{announcement}</span>
  <button
    type="button"
    class="live-status-trigger"
    class:expanded
    class:blocked={hasPendingInput}
    aria-expanded={jumpsToPending ? undefined : expanded}
    aria-controls={jumpsToPending ? undefined : detailsId}
    aria-label={jumpsToPending
      ? `Waiting for your input, elapsed ${elapsedText}. Jump to the pending request`
      : `${displayLabel}, elapsed ${elapsedText}`}
    onclick={handleTriggerClick}
  >
    <ChatStatusIcon status={hasPendingInput ? 'needs_input' : 'running'} size={15} decorative />
    <span class="status-shimmer" title={displayLabel}>{displayLabel}</span>
    <span class="status-meta">
      <span class="status-elapsed">{elapsedText}</span>
      {#if jumpsToPending}
        <span class="status-jump" aria-hidden="true">Review ↓</span>
      {:else}
        <ChevronRight size={13} class="status-chevron" aria-hidden="true" />
      {/if}
    </span>
  </button>

  {#if expanded && !jumpsToPending}
    <div id={detailsId} class="live-status-panel" role="region" aria-label="Live activity details">
      {#if toolCalls.length > 0}
        <div class="activity-tools">
          {#each toolCalls as tc (tc.id)}
            <details class="activity-tool">
              <summary>
                <Wrench size={11} aria-hidden="true" />
                <span class="activity-tool-title">{tc.title || tc.id}</span>
                {#if tc.kind}
                  <span class="activity-tool-kind">{tc.kind}</span>
                {/if}
                {#if tc.status}
                  <span class={`activity-tool-status ${statusClass(tc.status)}`}>
                    {tc.status}
                  </span>
                {/if}
              </summary>
              {#if tc.input !== undefined || tc.output !== undefined || tc.diff}
                <div class="activity-tool-body selectable">
                  {#if tc.input !== undefined && tc.input !== null}
                    <pre>{formatJson(tc.input)}</pre>
                  {/if}
                  {#if tc.output !== undefined && tc.output !== null}
                    <pre>{formatJson(tc.output)}</pre>
                  {/if}
                  {#if tc.diff}
                    {#if isUnifiedDiff(tc.diff)}
                      <GitDiffView rawDiff={tc.diff} compact maxHeight="260px" />
                    {:else}
                      <pre>{tc.diff}</pre>
                    {/if}
                  {/if}
                </div>
              {/if}
            </details>
          {/each}
        </div>
      {/if}

      {#if thoughts.length > 0}
        <div class="activity-thoughts selectable">
          {#each thoughts as thought, i (i)}
            <p class="activity-thought">{thought}</p>
          {/each}
        </div>
      {/if}

      {#if !hasActivity}
        <p class="activity-empty">Working…</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .live-status {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
    min-width: 0;
    width: 100%;
    max-width: 100%;
  }

  .live-status-trigger {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    padding: 2px 2px;
    border: none;
    border-radius: 6px;
    background: transparent;
    font-family: inherit;
    font-size: 13px;
    font-weight: 450;
    line-height: 1.4;
    letter-spacing: -0.005em;
    color: var(--text-secondary);
    cursor: pointer;
    text-align: left;
    transition: opacity 0.14s ease;
  }

  .live-status-trigger:hover .status-meta {
    color: var(--text-primary);
  }

  .live-status-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .live-status-trigger.blocked .status-shimmer {
    animation: none;
    background: none;
    color: var(--warning);
  }

  .status-jump {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--warning);
  }

  .status-shimmer {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    background: linear-gradient(
      100deg,
      var(--text-secondary) 0%,
      var(--text-secondary) 35%,
      var(--text-strong) 50%,
      var(--text-secondary) 65%,
      var(--text-secondary) 100%
    );
    background-size: 200% 100%;
    background-position: 150% 0;
    -webkit-background-clip: text;
    background-clip: text;
    color: transparent;
    animation: live-status-shimmer 2s linear infinite;
  }

  @keyframes live-status-shimmer {
    0% {
      background-position: 150% 0;
    }
    100% {
      background-position: -50% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .status-shimmer {
      animation: none;
      background: none;
      -webkit-background-clip: initial;
      background-clip: initial;
      color: var(--text-primary);
    }
  }

  .status-meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    color: var(--text-secondary);
    transition: color 0.14s ease;
  }

  .status-elapsed {
    font-variant-numeric: tabular-nums;
    font-size: 13px;
  }

  .live-status-trigger :global(.status-chevron) {
    opacity: 0.72;
    transition: transform 0.16s ease, opacity 0.14s ease;
  }

  .live-status-trigger:hover :global(.status-chevron) {
    opacity: 1;
  }

  .live-status-trigger.expanded :global(.status-chevron) {
    transform: rotate(90deg);
  }

  .live-status-panel {
    align-self: stretch;
    min-width: 0;
    max-width: 100%;
    margin-left: 4px;
    padding: 4px 0 4px 12px;
    border-left: 1.5px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .activity-tools {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    max-width: 100%;
  }

  .activity-tool {
    min-width: 0;
    max-width: 100%;
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    background: var(--bg-surface);
    padding: 6px 9px;
    font-size: 12px;
  }

  .activity-tool summary {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    color: var(--text-secondary);
    font-weight: 500;
    list-style: none;
  }

  .activity-tool summary::-webkit-details-marker {
    display: none;
  }

  .activity-tool-title {
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .activity-tool-kind {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .activity-tool-status {
    margin-left: auto;
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .activity-tool-status.ok {
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .activity-tool-status.err {
    background: rgba(229, 72, 77, 0.14);
    color: var(--danger);
  }

  .activity-tool-status.pending {
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .activity-tool-body {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
  }

  .activity-tool-body pre {
    margin: 0;
    padding: 7px 8px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    max-width: 100%;
    overflow-x: auto;
    max-height: 180px;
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

  .activity-thought,
  .activity-empty {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .activity-empty {
    color: var(--text-muted);
    font-size: 12px;
  }
</style>
