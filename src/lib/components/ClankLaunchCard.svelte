<script lang="ts">
  import { ChevronRight, PanelRightClose, Check, Square } from 'lucide-svelte';
  import { summarizeClankCard } from '../clankCard';
  import { resolveSwarmMemberAvatar } from '../robotAvatars';
  import type { SwarmMeta, SwarmSnapshot } from '../swarmTypes';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import RobotAvatar from './RobotAvatar.svelte';

  interface Props {
    swarm: SwarmMeta;
    snapshot?: SwarmSnapshot | null;
    isOpen?: boolean;
    /** Distinct stalled/quota alerts for this clank (`swarmStore.attentionCountForSwarm`). */
    attentionCount?: number;
    onToggle: () => void;
  }

  let { swarm, snapshot = null, isOpen = false, attentionCount = 0, onToggle }: Props = $props();

  const status = $derived(String(swarm.status || ''));
  const isLive = $derived(status === 'live');
  const isDone = $derived(status === 'done');
  const isStopped = $derived(status === 'stopped');
  const title = $derived(swarm.title?.trim() || 'Clank');
  const card = $derived(summarizeClankCard(swarm, snapshot, { attentionCount }));
  const cardAvatar = $derived(resolveSwarmMemberAvatar(swarm.id, 'coordinator'));
  const statusText = $derived(card.statusLabel);
  const summary = $derived(card.summaryLine);
  const liveStatus = $derived(card.liveStatus);
  const ariaLabel = $derived(
    `${isOpen ? 'Hide' : 'Open'} Clank UI: ${title} (${statusText}${
      liveStatus ? `, ${liveStatus}` : ''
    }${summary ? `, ${summary}` : ''})`
  );
</script>

<button
  type="button"
  class="clank-launch-card"
  class:live={isLive}
  class:done={isDone}
  class:open={isOpen}
  class:attention={card.hasAttention}
  aria-expanded={isOpen}
  aria-label={ariaLabel}
  onclick={onToggle}
>
  <span class="clank-icon" aria-hidden="true">
    <RobotAvatar
      avatar={cardAvatar.avatar}
      accent={cardAvatar.accent}
      hueRotate={cardAvatar.hueRotate}
      saturate={cardAvatar.saturate}
      name={title}
      size={30}
      rounded="rounded"
    />
  </span>

  <span class="clank-body">
    <span class="clank-title-row">
      <span class="clank-title">{title}</span>
      {#if card.hasAttention}
        <span class="clank-attention" aria-hidden="true">▲ {card.attentionCount}</span>
      {/if}
      <span class="clank-status" class:live={isLive} class:done={isDone} class:stopped={isStopped}>
        {#if isLive}
          <ChatStatusIcon status="running" size={11} seed={swarm.id} decorative />
        {:else if isDone}
          <Check size={10} strokeWidth={2.5} aria-hidden="true" />
        {:else if isStopped}
          <Square size={8} fill="currentColor" aria-hidden="true" />
        {/if}
        <span>{statusText}</span>
      </span>
    </span>
    {#if liveStatus}
      <span class="clank-live-status" title={liveStatus}>{liveStatus}</span>
    {/if}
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
    --clank-ease: var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
    width: 100%;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 11px;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition:
      background var(--motion-fast, 120ms) var(--clank-ease),
      border-color var(--motion-fast, 120ms) var(--clank-ease),
      box-shadow var(--motion-fast, 120ms) var(--clank-ease);
  }

  .clank-launch-card:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .clank-launch-card:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .clank-launch-card.live {
    border-color: color-mix(in srgb, var(--success) 32%, var(--border-subtle));
  }

  .clank-launch-card.live:hover {
    border-color: color-mix(in srgb, var(--success) 52%, var(--border-subtle));
  }

  .clank-launch-card.attention {
    border-color: var(--warning-border);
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
    background: color-mix(in srgb, var(--success) 14%, var(--bg-chat));
    color: var(--success);
  }

  /* The 160px basis makes the CTA wrap below the title before the two can collide. */
  .clank-body {
    flex: 1 1 160px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .clank-title-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 8px;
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
    background: var(--success-soft);
    color: var(--success);
  }

  .clank-status.done {
    background: var(--success-soft);
    color: var(--success);
  }

  .clank-attention {
    flex-shrink: 0;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--warning-border);
    background: var(--warning-soft);
    color: var(--warning);
    font-size: 11px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .clank-live-status {
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-primary);
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .clank-summary {
    font-size: 11.5px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .clank-cta {
    flex-shrink: 0;
    margin-left: auto;
    white-space: nowrap;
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
      background var(--motion-fast, 120ms) var(--clank-ease),
      border-color var(--motion-fast, 120ms) var(--clank-ease);
  }

  .clank-launch-card:hover .clank-cta {
    border-color: var(--border-medium);
  }

  .clank-launch-card.open .clank-cta {
    color: var(--accent-text);
    border-color: color-mix(in srgb, var(--accent-color) 36%, var(--border-subtle));
    background: color-mix(in srgb, var(--accent-color) 10%, var(--bg-chat));
  }
</style>
