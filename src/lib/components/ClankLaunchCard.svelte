<script lang="ts">
  import { Network, ChevronRight, PanelRightClose, Check, Square } from 'lucide-svelte';
  import { clankStatusLabel, clankSummaryLine } from '../clankCard';
  import type { SwarmMeta, SwarmSnapshot } from '../swarmTypes';

  interface Props {
    swarm: SwarmMeta;
    snapshot?: SwarmSnapshot | null;
    isOpen?: boolean;
    onToggle: () => void;
  }

  let { swarm, snapshot = null, isOpen = false, onToggle }: Props = $props();

  const status = $derived(String(swarm.status || ''));
  const isLive = $derived(status === 'live');
  const isDone = $derived(status === 'done');
  const isStopped = $derived(status === 'stopped');
  const title = $derived(swarm.title?.trim() || 'Clank');
  const statusText = $derived(clankStatusLabel(status));
  const summary = $derived(clankSummaryLine(swarm, snapshot));
  const ariaLabel = $derived(
    `${isOpen ? 'Hide' : 'Open'} Clank UI: ${title} (${statusText}${summary ? `, ${summary}` : ''})`
  );
</script>

<button
  type="button"
  class="clank-launch-card"
  class:live={isLive}
  class:done={isDone}
  class:open={isOpen}
  aria-expanded={isOpen}
  aria-label={ariaLabel}
  onclick={onToggle}
>
  <span class="clank-icon" aria-hidden="true">
    <Network size={15} />
  </span>

  <span class="clank-body">
    <span class="clank-title-row">
      <span class="clank-title">{title}</span>
      <span class="clank-status" class:live={isLive} class:done={isDone} class:stopped={isStopped}>
        {#if isLive}
          <span class="clank-live-dot" aria-hidden="true"></span>
        {:else if isDone}
          <Check size={10} strokeWidth={2.5} aria-hidden="true" />
        {:else if isStopped}
          <Square size={8} fill="currentColor" aria-hidden="true" />
        {/if}
        <span>{statusText}</span>
      </span>
    </span>
    <span class="clank-summary">{summary}</span>
  </span>

  <span class="clank-cta" aria-hidden="true">
    {#if isOpen}
      <span>Hide Clank</span>
      <PanelRightClose size={13} />
    {:else}
      <span>Open Clank</span>
      <ChevronRight size={14} />
    {/if}
  </span>
</button>

<style>
  .clank-launch-card {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition:
      background 0.14s ease,
      border-color 0.14s ease,
      box-shadow 0.14s ease;
  }

  .clank-launch-card:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .clank-launch-card:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .clank-launch-card.live {
    border-color: color-mix(in srgb, #22c55e 32%, var(--border-subtle));
  }

  .clank-launch-card.live:hover {
    border-color: color-mix(in srgb, #22c55e 52%, var(--border-subtle));
  }

  .clank-launch-card.open {
    border-color: color-mix(in srgb, var(--accent-color) 48%, var(--border-subtle));
    background: color-mix(in srgb, var(--accent-color) 6%, var(--bg-elevated));
  }

  .clank-icon {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: color-mix(in srgb, #ec4899 14%, var(--bg-chat));
    color: #ec4899;
  }

  .clank-launch-card.done .clank-icon {
    background: color-mix(in srgb, #22c55e 14%, var(--bg-chat));
    color: #22c55e;
  }

  .clank-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .clank-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .clank-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .clank-status {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    background: color-mix(in srgb, var(--text-muted) 14%, transparent);
    color: var(--text-secondary);
  }

  .clank-status.live {
    background: color-mix(in srgb, #22c55e 16%, transparent);
    color: #22c55e;
  }

  .clank-status.done {
    background: color-mix(in srgb, #22c55e 12%, transparent);
    color: #16a34a;
  }

  .clank-live-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: #22c55e;
    animation: clank-dot-pulse 1.6s ease-in-out infinite;
  }

  @keyframes clank-dot-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.45;
      transform: scale(0.85);
    }
  }

  .clank-summary {
    font-size: 12px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .clank-cta {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px 10px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-strong);
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    transition:
      background 0.14s ease,
      border-color 0.14s ease;
  }

  .clank-launch-card:hover .clank-cta {
    border-color: var(--border-medium);
  }

  .clank-launch-card.open .clank-cta {
    color: var(--accent-color);
    border-color: color-mix(in srgb, var(--accent-color) 36%, var(--border-subtle));
    background: color-mix(in srgb, var(--accent-color) 10%, var(--bg-chat));
  }
</style>
