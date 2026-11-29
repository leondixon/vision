<script lang="ts">
  import { store } from '../stores/app.svelte';
</script>

{#if store.deleteTarget}
  {@const bot = store.deleteTarget}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={() => (store.deleteTarget = null)}>
    <div class="dialog" onclick={(e) => e.stopPropagation()}>
      <h3>Delete “{bot.name}”</h3>
      <p>This permanently deletes the Bot and its chat history. This can't be undone.</p>
      <div class="actions">
        <button class="cancel-btn" onclick={() => (store.deleteTarget = null)}>Cancel</button>
        <button class="delete-btn" onclick={() => store.deleteBot(bot.id)}>Delete</button>
      </div>
    </div>
  </div>
{:else if store.deleteThreadTarget}
  {@const thread = store.deleteThreadTarget}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={() => (store.deleteThreadTarget = null)}>
    <div class="dialog" onclick={(e) => e.stopPropagation()}>
      <h3>Delete “#{thread.slug}”</h3>
      <p>This permanently deletes the thread and all of its messages. This can't be undone.</p>
      <div class="actions">
        <button class="cancel-btn" onclick={() => (store.deleteThreadTarget = null)}>Cancel</button>
        <button class="delete-btn" onclick={() => store.deleteThread(thread.id)}>Delete</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 350;
    animation: fade-in 0.1s ease-out;
  }

  .dialog {
    width: 320px;
    background: #1f1f21;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 16px;
    padding: 18px 18px 16px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.7);
  }

  h3 {
    margin: 0 0 8px;
    font-size: 15.5px;
    font-weight: 600;
    color: #f5f5f5;
  }

  p {
    margin: 0 0 18px;
    font-size: 13.5px;
    color: #a1a1aa;
    line-height: 1.45;
  }

  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .cancel-btn {
    height: 36px;
    border-radius: 999px;
    background: #27272a;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #f0f0f0;
    font-size: 13.5px;
    font-weight: 500;
  }

  .cancel-btn:hover {
    background: #323236;
  }

  .delete-btn {
    height: 36px;
    border-radius: 999px;
    background: #e53945;
    color: #ffffff;
    font-size: 13.5px;
    font-weight: 500;
  }

  .delete-btn:hover {
    background: #f04450;
  }
</style>
