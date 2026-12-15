<script lang="ts">
  import { CircleAlert, CircleCheck, Info, X } from 'lucide-svelte';
  import { store, type Toast } from '../../stores/app.svelte';
  import { Button, IconButton } from '../ui';

  const politeToasts = $derived(store.toasts.filter((t) => t.variant !== 'error'));
  const errorToasts = $derived(store.toasts.filter((t) => t.variant === 'error'));
  const hoveredToasts = new Set<string>();

  function pauseOnHover(id: string) {
    hoveredToasts.add(id);
    store.pauseToast(id);
  }

  function resumeOnLeave(id: string, el: HTMLElement) {
    hoveredToasts.delete(id);
    if (!el.contains(document.activeElement)) store.resumeToast(id);
  }

  function resumeOnBlur(id: string, e: FocusEvent) {
    const el = e.currentTarget as HTMLElement;
    if (e.relatedTarget instanceof Node && el.contains(e.relatedTarget)) return;
    if (!hoveredToasts.has(id)) store.resumeToast(id);
  }
</script>

<div class="toast-stack">
  <div class="toast-region" role="status" aria-live="polite" aria-label="Notifications">
    {#each politeToasts as toast (toast.id)}
      {@render toastCard(toast)}
    {/each}
  </div>
  <div class="toast-region" role="alert" aria-label="Error notifications">
    {#each errorToasts as toast (toast.id)}
      {@render toastCard(toast)}
    {/each}
  </div>
</div>

{#snippet toastCard(toast: Toast)}
  <div
    class="toast toast-{toast.variant}"
    role="group"
    aria-label={toast.variant === 'error' ? 'Error' : toast.variant === 'success' ? 'Success' : 'Notice'}
    onmouseenter={() => pauseOnHover(toast.id)}
    onmouseleave={(e) => resumeOnLeave(toast.id, e.currentTarget)}
    onfocusin={() => store.pauseToast(toast.id)}
    onfocusout={(e) => resumeOnBlur(toast.id, e)}
  >
    <span class="toast-icon" aria-hidden="true">
      {#if toast.variant === 'error'}
        <CircleAlert size={15} />
      {:else if toast.variant === 'success'}
        <CircleCheck size={15} />
      {:else}
        <Info size={15} />
      {/if}
    </span>
    <span class="toast-message">{toast.message}</span>
    {#if toast.actionLabel}
      <Button variant="secondary" size="xs" onclick={() => store.runToastAction(toast.id)}>
        {toast.actionLabel}
      </Button>
    {/if}
    <IconButton
      ariaLabel="Dismiss notification"
      title=""
      size="xs"
      onclick={() => store.dismissToast(toast.id)}
    >
      <X size={13} aria-hidden="true" />
    </IconButton>
  </div>
{/snippet}

<style>
  .toast-stack {
    position: absolute;
    right: 16px;
    bottom: 96px;
    z-index: var(--z-toast);
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    max-width: min(380px, calc(100% - 32px));
    pointer-events: none;
  }

  .toast-region {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    padding: 7px 6px 7px 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: var(--radius-md);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    box-shadow: var(--shadow-toast);
    animation: toast-in var(--motion-base) var(--ease-out);
  }

  .toast-success {
    border-color: var(--success-border);
  }

  .toast-error {
    border-color: var(--danger-border);
  }

  .toast-icon {
    flex: none;
    display: inline-flex;
    color: var(--accent-text);
  }

  .toast-success .toast-icon {
    color: var(--success);
  }

  .toast-error .toast-icon {
    color: var(--danger);
  }

  .toast-message {
    flex: 1;
    min-width: 0;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: none;
    }
  }
</style>
