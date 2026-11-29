<script lang="ts">
  import { store } from '../stores/app.svelte';

  let deleting = $state(false);
  let errorMsg = $state<string | null>(null);

  const isOpen = $derived(Boolean(store.deleteTarget || store.deleteThreadTarget));

  $effect(() => {
    // Reset transient state whenever the target changes
    void store.deleteTarget;
    void store.deleteThreadTarget;
    deleting = false;
    errorMsg = null;
  });

  function close() {
    if (deleting) return;
    errorMsg = null;
    store.deleteTarget = null;
    store.deleteThreadTarget = null;
  }

  async function confirmDelete() {
    if (deleting) return;
    const bot = store.deleteTarget;
    const thread = store.deleteThreadTarget;
    if (!bot && !thread) return;

    deleting = true;
    errorMsg = null;
    try {
      if (bot) {
        await store.deleteBot(bot.id);
      } else if (thread) {
        await store.deleteThread(thread.id);
      }
    } catch (e: any) {
      errorMsg = e?.message || 'Failed to delete. Please try again.';
    } finally {
      deleting = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!isOpen) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      close();
    } else if (e.key === 'Enter') {
      e.preventDefault();
      confirmDelete();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if store.deleteTarget}
  {@const bot = store.deleteTarget}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="dialog" role="alertdialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <h3>Delete “{bot.name}”</h3>
      <p>This permanently deletes the Bot and its chat history. This can't be undone.</p>
      {#if errorMsg}
        <div class="error-msg" role="alert">{errorMsg}</div>
      {/if}
      <div class="actions">
        <button class="cancel-btn" disabled={deleting} onclick={close}>Cancel</button>
        <button class="delete-btn" disabled={deleting} onclick={confirmDelete}>
          {deleting ? 'Deleting...' : 'Delete'}
        </button>
      </div>
    </div>
  </div>
{:else if store.deleteThreadTarget}
  {@const thread = store.deleteThreadTarget}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="dialog" role="alertdialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <h3>Delete “#{thread.slug}”</h3>
      <p>This permanently deletes the thread and all of its messages. This can't be undone.</p>
      {#if errorMsg}
        <div class="error-msg" role="alert">{errorMsg}</div>
      {/if}
      <div class="actions">
        <button class="cancel-btn" disabled={deleting} onclick={close}>Cancel</button>
        <button class="delete-btn" disabled={deleting} onclick={confirmDelete}>
          {deleting ? 'Deleting...' : 'Delete'}
        </button>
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
    width: 328px;
    max-width: calc(100vw - 32px);
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 16px;
    padding: 18px 18px 16px;
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.45);
  }

  h3 {
    margin: 0 0 8px;
    font-size: 15.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  p {
    margin: 0 0 16px;
    font-size: 13.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .error-msg {
    margin: 0 0 14px;
    padding: 8px 10px;
    border-radius: 10px;
    background: rgba(229, 57, 69, 0.12);
    border: 1px solid rgba(229, 57, 69, 0.35);
    color: var(--danger);
    font-size: 12.5px;
    line-height: 1.4;
  }

  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .cancel-btn {
    height: 36px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 500;
  }

  .cancel-btn:hover:not(:disabled) {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .delete-btn {
    height: 36px;
    border-radius: 999px;
    background: var(--danger);
    color: #ffffff;
    font-size: 13.5px;
    font-weight: 500;
  }

  .delete-btn:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .cancel-btn:disabled,
  .delete-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }
</style>
