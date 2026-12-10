<script lang="ts">
  import { Sparkles, Layers, Loader2 } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { SwarmSuggestion } from '../types';

  interface Props {
    threadId: string;
    suggestion: SwarmSuggestion;
    busy?: boolean;
  }

  let { threadId, suggestion, busy = false }: Props = $props();

  let acting = $state<'accept' | 'dismiss' | null>(null);

  const trackCount = $derived(suggestion.tracks?.length ?? 0);
  const disabled = $derived(busy || acting !== null);

  async function handleAction(action: 'accept' | 'dismiss') {
    if (disabled) return;
    acting = action;
    try {
      await store.decideThreadSwarm(threadId, action);
    } finally {
      acting = null;
    }
  }
</script>

<div class="swarm-sug-card" role="region" aria-label="Parallelizable work suggestion">
  <div class="ss-hdr">
    <div class="ss-title-row">
      <span class="ss-ico" aria-hidden="true">
        <Sparkles size={12} />
      </span>
      <span class="ss-title">Parallelizable work detected</span>
      <span class="ss-count">
        <Layers size={10.5} />
        <span>{trackCount} tracks</span>
      </span>
    </div>
  </div>

  {#if suggestion.reason}
    <p class="ss-reason">{suggestion.reason}</p>
  {/if}

  <ul class="ss-tracks" aria-label="Proposed parallel tracks">
    {#each suggestion.tracks as track, idx (`${track.title}-${idx}`)}
      <li class="ss-track-row">
        <span class="ss-track-idx" aria-hidden="true">{idx + 1}</span>
        <span class="ss-track-title">{track.title}</span>
        {#if track.scope}
          <code class="ss-track-scope" title={track.scope}>{track.scope}</code>
        {/if}
        {#if track.model_tier}
          <span class="ss-track-tier" class:is-hydrogen={track.model_tier.toLowerCase() === 'hydrogen'}>
            {track.model_tier.toLowerCase() === 'hydrogen' ? 'Hydrogen' : 'Neon'}
          </span>
        {/if}
      </li>
    {/each}
  </ul>

  <div class="ss-actions">
    <button
      type="button"
      class="ss-btn primary"
      {disabled}
      onclick={() => handleAction('accept')}
    >
      {#if acting === 'accept'}
        <Loader2 size={11.5} class="spin" />
        <span>Starting Swarm…</span>
      {:else}
        <Sparkles size={11.5} />
        <span>Run as Swarm ({trackCount} tracks)</span>
      {/if}
    </button>

    <button
      type="button"
      class="ss-btn ghost"
      {disabled}
      onclick={() => handleAction('dismiss')}
    >
      {acting === 'dismiss' ? 'Updating…' : 'Single pass'}
    </button>
  </div>
</div>

<style>
  .swarm-sug-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 8px;
    background: rgba(94, 106, 210, 0.08);
    border: 1px solid rgba(94, 106, 210, 0.28);
  }

  :global(:root[data-theme='light']) .swarm-sug-card {
    background: rgba(94, 106, 210, 0.06);
    border-color: rgba(94, 106, 210, 0.24);
  }

  .ss-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .ss-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .ss-ico {
    width: 19px;
    height: 19px;
    border-radius: 5px;
    background: rgba(94, 106, 210, 0.18);
    color: #a5aeff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  :global(:root[data-theme='light']) .ss-ico {
    color: #4650b5;
  }

  .ss-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .ss-count {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 18px;
    padding: 0 6px;
    border-radius: 999px;
    background: rgba(94, 106, 210, 0.16);
    color: #a5aeff;
    font-size: 10.5px;
    font-weight: 600;
  }

  :global(:root[data-theme='light']) .ss-count {
    color: #4650b5;
  }

  .ss-reason {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .ss-tracks {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .ss-track-row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 8px;
    border-radius: 6px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    min-width: 0;
  }

  .ss-track-idx {
    width: 16px;
    height: 16px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-muted);
    font-size: 10px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .ss-track-title {
    font-weight: 500;
    color: var(--text-primary);
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ss-track-scope {
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.5px;
    color: var(--text-muted);
    background: var(--bg-surface);
    padding: 1px 5px;
    border-radius: 4px;
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .ss-track-tier {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(94, 106, 210, 0.14);
    color: #a5aeff;
    flex-shrink: 0;
  }

  .ss-track-tier.is-hydrogen {
    background: rgba(16, 185, 129, 0.14);
    color: #34d399;
  }

  :global(:root[data-theme='light']) .ss-track-tier {
    color: #4650b5;
  }

  :global(:root[data-theme='light']) .ss-track-tier.is-hydrogen {
    color: #047857;
  }

  .ss-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 2px;
  }

  .ss-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 10px;
    border-radius: 6px;
    font-size: 11.5px;
    font-weight: 550;
    cursor: pointer;
    transition: filter 110ms ease, background-color 110ms ease, border-color 110ms ease;
  }

  .ss-btn.primary {
    border: 1px solid transparent;
    background: var(--accent-color, #5e6ad2);
    color: #ffffff;
  }

  .ss-btn.primary:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .ss-btn.ghost {
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
  }

  .ss-btn.ghost:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .ss-btn:disabled {
    opacity: 0.48;
    cursor: not-allowed;
  }

  :global(.spin) {
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
