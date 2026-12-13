<script lang="ts">
  import { ShieldAlert, Check, X } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { PermissionOption, PermissionRequestEvent } from '../types';

  interface Props {
    permission: PermissionRequestEvent;
  }

  let { permission }: Props = $props();
  let busy = $state(false);

  function optionVariant(opt: PermissionOption): 'allow' | 'always' | 'deny' {
    const k = opt.kind.toLowerCase();
    if (k.includes('reject') || k.includes('deny')) return 'deny';
    if (k.includes('always')) return 'always';
    return 'allow';
  }

  async function selectOption(opt: PermissionOption) {
    if (busy) return;
    busy = true;
    try {
      await store.respondPermission(permission.id, 'selected', opt.option_id);
    } finally {
      busy = false;
    }
  }

  async function cancelPermission() {
    if (busy) return;
    busy = true;
    try {
      await store.respondPermission(permission.id, 'cancelled');
    } finally {
      busy = false;
    }
  }
</script>

<section
  class="perm-card"
  aria-label={`Permission request: ${permission.title}`}
>
  <div class="perm-header">
    <div class="perm-title-wrap">
      <ShieldAlert size={15} class="perm-icon" />
      <span class="perm-heading">Permission required</span>
      {#if permission.kind}
        <span class="perm-badge">{permission.kind}</span>
      {/if}
      {#if permission.agent_id}
        <span class="perm-agent">{permission.agent_id}</span>
      {/if}
    </div>
  </div>

  <p class="perm-title selectable">{permission.title}</p>

  <div class="perm-actions" role="group" aria-label="Permission choices">
    {#each permission.options as opt (opt.option_id)}
      {@const variant = optionVariant(opt)}
      <button
        type="button"
        class="perm-btn"
        class:allow={variant === 'allow'}
        class:always={variant === 'always'}
        class:deny={variant === 'deny'}
        disabled={busy}
        onclick={() => void selectOption(opt)}
      >
        {#if variant === 'deny'}
          <X size={13} />
        {:else}
          <Check size={13} />
        {/if}
        <span>{opt.name}</span>
      </button>
    {/each}

    {#if permission.options.length === 0}
      <button
        type="button"
        class="perm-btn deny"
        disabled={busy}
        onclick={() => void cancelPermission()}
      >
        <X size={13} />
        <span>Cancel</span>
      </button>
    {/if}
  </div>
</section>

<style>
  .perm-card {
    margin: 8px 0;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid rgba(245, 158, 11, 0.35);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .perm-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .perm-title-wrap {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .perm-title-wrap :global(.perm-icon) {
    color: #f59e0b;
    flex-shrink: 0;
  }

  .perm-heading {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .perm-badge,
  .perm-agent {
    font-size: 10.5px;
    font-family: var(--font-mono);
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .perm-title {
    margin: 0;
    font-size: 13px;
    color: var(--text-primary);
    line-height: 1.45;
    word-break: break-word;
  }

  .perm-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }

  .perm-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 11px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-primary);
    transition: background 0.12s ease, opacity 0.12s ease;
  }

  .perm-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .perm-btn.allow {
    background: var(--accent-color);
    border-color: transparent;
    color: #ffffff;
  }

  .perm-btn.allow:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .perm-btn.always {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.35);
    color: #22c55e;
  }

  .perm-btn.always:hover:not(:disabled) {
    background: rgba(34, 197, 94, 0.22);
  }

  .perm-btn.deny {
    background: rgba(229, 72, 77, 0.12);
    border-color: rgba(229, 72, 77, 0.32);
    color: var(--danger);
  }

  .perm-btn.deny:hover:not(:disabled) {
    background: rgba(229, 72, 77, 0.2);
  }

  .perm-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
