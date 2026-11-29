<script lang="ts">
  import { X } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';

  const shortcuts = [
    ['Search Bots, chats, settings', '⌘ K'],
    ['Create new Bot', '⌘ N'],
    ['New Thread', '⌘ ⇧ N'],
    ['Team Bots & Templates', '⌘ T'],
    ['Dictate message', '⌘ D'],
    ['Open Settings', '⌘ ,'],
    ['Toggle Bot inspector drawer', '⌘ I'],
    ['Send message', 'Enter'],
    ['New line in composer', 'Shift + Enter'],
    ['Close modal or drawer', 'Esc']
  ];
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={() => (store.shortcutsOpen = false)}>
  <div class="modal" onclick={(e) => e.stopPropagation()}>
    <div class="head">
      <h3>Keyboard shortcuts</h3>
      <button class="x-btn" onclick={() => (store.shortcutsOpen = false)}>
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
  }

  .modal {
    width: 400px;
    background: #1f1f21;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 16px;
    padding: 18px 20px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.65);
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
  }

  .x-btn {
    color: var(--text-secondary);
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
    font-size: 13.5px;
    color: #d4d4d8;
  }

  kbd {
    font-family: var(--font-mono);
    font-size: 12px;
    background: #2b2b2f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 6px;
    padding: 2px 7px;
    color: #f3f3f3;
  }
</style>
