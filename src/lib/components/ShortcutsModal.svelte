<script lang="ts">
  import { X } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';

  const isMac = $derived.by(() => {
    if (typeof window === 'undefined') return true;
    if (window.clankers?.platform) {
      return window.clankers.platform === 'darwin';
    }
    return /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
  });

  const mod = $derived(isMac ? '⌘' : 'Ctrl');

  const shortcuts = $derived.by(() => {
    const m = mod;
    const sendWithMod = Boolean(store.settings.send_with_cmd_enter);
    return [
      ['Search Bots, chats, settings', `${m} K`],
      ['Create new Bot', `${m} N`],
      ['New Thread', `${m} ⇧ N`],
      ['Team Bots & Templates', `${m} T`],
      ['Dictate message', `${m} D`],
      ['Open Settings', `${m} ,`],
      ['Toggle Bot inspector drawer', `${m} I`],
      ['Toggle Website & Artifact Viewer', `${m} E`],
      ['Send message', sendWithMod ? `${m} + Enter` : 'Enter'],
      ['New line in composer', sendWithMod ? 'Enter' : 'Shift + Enter'],
      ['Close modal or drawer', 'Esc']
    ];
  });

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      store.shortcutsOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.shortcutsOpen = false)}>
  <div class="modal" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <div class="head">
      <h3>Keyboard shortcuts</h3>
      <button
        class="x-btn"
        onclick={() => (store.shortcutsOpen = false)}
        aria-label="Close"
      >
        <X size={16} />
      </button>
    </div>
    <div class="list">
      {#each shortcuts as [label, key]}
        <div class="s-row">
          <span>{label}</span>
          <kbd>{key}</kbd>
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 320;
    animation: fade-in 0.1s ease-out;
  }

  .modal {
    width: 400px;
    max-width: calc(100vw - 32px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 16px;
    padding: 18px 20px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.5);
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 14px;
  }

  h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .x-btn {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .x-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .s-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font-size: 13.5px;
    color: var(--text-primary);
  }

  kbd {
    font-family: var(--font-mono);
    font-size: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 6px;
    padding: 2px 7px;
    color: var(--text-strong);
    white-space: nowrap;
  }
</style>
