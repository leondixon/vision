<script lang="ts">
  import { ChevronRight } from 'lucide-svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import ToolStepList from './ToolStepList.svelte';
  import WorkingSpark from './WorkingSpark.svelte';
  import { formatElapsedDuration } from '../chatStreams';
  import { filterVisibleToolCalls } from '../toolSteps';
  import { stickToBottom } from '../stickToBottom';
  import { store } from '../stores/app.svelte';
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
    /** `false` renders a static live row (no chevron or details disclosure) for callers without activity data. */
    expandable?: boolean;
  }

  let {
    label,
    startedAt,
    toolCalls = [],
    thoughts = [],
    hasPendingInput = false,
    onJumpToPending,
    expandable = true
  }: Props = $props();

  const detailMode = $derived(store.transcriptDetailMode);
  // null = follow the transcript detail mode; a click pins the reader's choice for this turn.
  let userExpanded = $state<boolean | null>(null);
  const expanded = $derived(userExpanded ?? detailMode === 'verbose');
  // A detail-mode change (Ctrl+O) wins over an earlier manual toggle.
  $effect(() => {
    void detailMode;
    userExpanded = null;
  });
  let panelInnerEl = $state<HTMLDivElement | null>(null);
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
  const visibleThoughts = $derived(thoughts.filter((t) => t.trim().length > 0));
  const inlineThought = $derived(
    detailMode === 'thinking' && visibleThoughts.length > 0
      ? visibleThoughts[visibleThoughts.length - 1]
      : null
  );
  const panelThoughts = $derived(detailMode === 'thinking' ? [] : visibleThoughts);
  const visibleToolCalls = $derived(filterVisibleToolCalls(toolCalls));
  const hasActivity = $derived(visibleToolCalls.length > 0 || panelThoughts.length > 0);
  // The shimmer is the motion; a trailing ellipsis would double it up.
  const displayLabel = $derived(
    hasPendingInput ? 'Waiting for your input' : label.replace(/(?:\.{3}|…)\s*$/, '')
  );
  const jumpsToPending = $derived(hasPendingInput && !!onJumpToPending);
  const panelOpen = $derived(expanded && !jumpsToPending);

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
    userExpanded = !expanded;
  }
</script>

<div class="live-status">
  <span class="sr-only" aria-live="polite" aria-atomic="true">{announcement}</span>
  {#if !expandable && !jumpsToPending}
    <div
      class="live-status-trigger static"
      class:blocked={hasPendingInput}
      role="group"
      aria-label={`${displayLabel}, elapsed ${elapsedText}`}
    >
      {#if hasPendingInput}
        <ChatStatusIcon status="needs_input" size={15} decorative />
      {:else}
        <WorkingSpark size={15} />
      {/if}
      <span class="status-shimmer" title={displayLabel} aria-hidden="true">{displayLabel}</span>
      <span class="status-meta" aria-hidden="true">
        <span class="status-elapsed">{elapsedText}</span>
      </span>
    </div>
  {:else}
  <button
    type="button"
    class="live-status-trigger"
    class:expanded={panelOpen}
    class:blocked={hasPendingInput}
    aria-expanded={jumpsToPending ? undefined : expanded}
    aria-controls={jumpsToPending ? undefined : detailsId}
    aria-label={jumpsToPending
      ? `Waiting for your input, elapsed ${elapsedText}. Jump to the pending request`
      : `${displayLabel}, elapsed ${elapsedText}`}
    onclick={handleTriggerClick}
  >
    {#if hasPendingInput}
      <ChatStatusIcon status="needs_input" size={15} decorative />
    {:else}
      <WorkingSpark size={15} />
    {/if}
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
  {/if}

  {#if inlineThought}
    <p class="live-thought selectable" aria-label="Latest thought">{inlineThought}</p>
  {/if}

  {#if expandable}
  <div class="disclosure" class:open={panelOpen}>
    <div class="disclosure-inner" inert={!panelOpen}>
      <!-- Capped height; stays pinned to the newest tool unless the reader scrolls up inside it. -->
      <div
        id={detailsId}
        class="live-status-panel"
        role="region"
        aria-label="Live activity details"
        use:stickToBottom={{ contentEl: panelInnerEl }}
      >
        <div class="live-status-panel-inner" bind:this={panelInnerEl}>
          {#if visibleToolCalls.length > 0}
            <ToolStepList toolCalls={visibleToolCalls} defaultOpen={detailMode === 'verbose'} />
          {/if}

          {#if panelThoughts.length > 0}
            <div class="activity-thoughts selectable">
              {#each panelThoughts as thought, i (i)}
                <p class="activity-thought">{thought}</p>
              {/each}
            </div>
          {/if}

          {#if !hasActivity}
            <p class="activity-empty">Working</p>
          {/if}
        </div>
      </div>
    </div>
  </div>
  {/if}
</div>

<style>
  .live-status {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    /* No gap: the collapsed disclosure stays in flow, so spacing lives inside it. */
    gap: 0;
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
    transition: opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .live-status-trigger.static {
    cursor: default;
  }

  .live-status-trigger:hover .status-meta {
    color: var(--text-primary);
  }

  .live-status-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .status-jump {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--warning);
  }

  /* Left-to-right sweep clipped to the text; label swaps and elapsed seconds stay instant. */
  .status-shimmer {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
    background: linear-gradient(
      90deg,
      var(--text-secondary) 0%,
      var(--text-secondary) 40%,
      var(--text-primary) 50%,
      var(--text-secondary) 60%,
      var(--text-secondary) 100%
    );
    background-size: 250% 100%;
    background-clip: text;
    -webkit-background-clip: text;
    -webkit-text-fill-color: transparent;
    animation: status-shimmer var(--dur-shimmer, 2s) linear infinite;
  }

  @keyframes status-shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: 0% 0;
    }
  }

  .live-status-trigger.blocked .status-shimmer {
    animation: none;
    background: none;
    color: var(--warning);
    -webkit-text-fill-color: currentColor;
  }

  @media (prefers-reduced-motion: reduce) {
    .status-shimmer {
      animation: none;
      background: none;
      color: var(--text-primary);
      -webkit-text-fill-color: currentColor;
    }
  }

  .status-meta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    color: var(--text-secondary);
    transition: color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .status-elapsed {
    font-variant-numeric: tabular-nums;
    font-size: 13px;
  }

  .live-status-trigger :global(.status-chevron) {
    opacity: 0.72;
    transition:
      transform var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .live-status-trigger:hover :global(.status-chevron) {
    opacity: 1;
  }

  .live-status-trigger.expanded :global(.status-chevron) {
    transform: rotate(90deg);
  }

  .live-thought {
    margin: 4px 0 0 23px;
    max-width: calc(100% - 23px);
    color: var(--text-muted);
    font-size: 12.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  /* Stays mounted so open/close animates height; `inert` keeps collapsed content out of tab order. */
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
    .live-status-trigger :global(.status-chevron) {
      transition: none;
    }
  }

  .live-status-panel {
    min-width: 0;
    max-width: 100%;
    max-height: min(320px, 42vh);
    overflow-y: auto;
    overscroll-behavior: contain;
    margin: 6px 0 0 4px;
    padding: 4px 4px 4px 12px;
    border-left: 1.5px solid var(--border-subtle);
  }

  .live-status-panel-inner {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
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
