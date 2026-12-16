<script lang="ts">
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import { store } from '../../stores/app.svelte';
  import type { RunningChatEntry } from '../../types';

  let now = $state(Date.now());

  // One shared 1s ticker; this section only mounts while something is running.
  $effect(() => {
    const handle = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(handle);
  });

  const teamView = $derived(store.workspaceView === 'team');

  function formatElapsed(startedAt: number): string {
    const totalSec = Math.max(0, Math.floor((now - startedAt) / 1000));
    if (totalSec < 60) return `${totalSec}s`;
    const min = Math.floor(totalSec / 60);
    if (min < 60) return `${min}m ${String(totalSec % 60).padStart(2, '0')}s`;
    return `${Math.floor(min / 60)}h ${String(min % 60).padStart(2, '0')}m`;
  }

  function runningLabel(entry: RunningChatEntry): string {
    const state = entry.status === 'needs_input' ? 'needs your input' : 'running';
    return `${entry.chat.title || 'New chat'}, ${state}${entry.projectName ? `, in ${entry.projectName}` : ''}`;
  }
</script>

<section class="running" aria-labelledby="sb-group-running">
  <div class="running-hdr">
    <h2 class="running-label" id="sb-group-running">
      Running <span class="running-count">{store.runningChats.length}</span>
    </h2>
  </div>
  <ul class="running-list" role="list">
    {#each store.runningChats as entry (entry.chat.id)}
      {@const active = !teamView && store.activeChatId === entry.chat.id}
      <li class="running-item" class:active>
        <button
          type="button"
          class="running-btn"
          aria-current={active ? 'page' : undefined}
          aria-label={runningLabel(entry)}
          onclick={() => void store.openChatFromNotification(entry.chat.id)}
        >
          <ChatStatusIcon status={entry.status} seed={entry.chat.id} size={14} />
          <span class="running-text">
            <span class="running-title" title={entry.chat.title || 'New chat'}>{entry.chat.title || 'New chat'}</span>
            {#if entry.projectName}
              <span class="running-project">{entry.projectName}</span>
            {/if}
          </span>
          {#if entry.startedAt}
            <span class="running-elapsed" aria-hidden="true">{formatElapsed(entry.startedAt)}</span>
          {/if}
        </button>
      </li>
    {/each}
  </ul>
</section>

<style>
  .running {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .running-hdr {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px 2px;
  }

  .running-label {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .running-count {
    margin-left: 2px;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
  }

  .running-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .running-item {
    display: flex;
    align-items: center;
    border-radius: var(--radius-md, 8px);
  }

  .running-item:hover,
  .running-item:focus-within {
    background: var(--sidebar-row-hover);
  }

  .running-item.active {
    background: var(--bg-selected);
  }

  .running-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: var(--row-h, 32px);
    padding: 4px 8px;
    border: none;
    border-radius: var(--radius-md, 8px);
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-ui, 13.5px);
    text-align: left;
    cursor: pointer;
  }

  .running-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .running-text {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 6px;
  }

  .running-title {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .running-project {
    flex: 0 10 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .running-elapsed {
    flex: none;
    min-width: 4ch;
    text-align: right;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }
</style>
