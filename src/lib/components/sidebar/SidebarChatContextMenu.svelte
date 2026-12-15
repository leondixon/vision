<script lang="ts" module>
  export type ChatContextAction = 'pin' | 'rename' | 'archive' | 'restore' | 'delete' | 'beside';
</script>

<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { Archive, ArchiveRestore, Columns2, Pencil, Pin, Trash2 } from 'lucide-svelte';
  import { Kbd } from '../ui';
  import { registerEscapeLayer } from '../../escapeStack';
  import { listenOutsideClick } from '../../outsideClick';
  import type { Chat } from '../../types';

  interface Props {
    chat: Chat;
    /** Requested viewport position; clamped on mount so the menu stays on screen. */
    x: number;
    y: number;
    active: boolean;
    beside: boolean;
    confirmingDelete: boolean;
    onAction: (action: ChatContextAction) => void;
    onClose: (restoreFocus: boolean) => void;
  }

  let { chat, x, y, active, beside, confirmingDelete, onAction, onClose }: Props = $props();

  const VIEWPORT_PAD = 8;

  let menuEl = $state<HTMLDivElement | null>(null);
  let left = $state(untrack(() => x));
  let top = $state(untrack(() => y));

  function menuItems(): HTMLButtonElement[] {
    return [...(menuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? [])];
  }

  onMount(() => {
    if (menuEl) {
      const rect = menuEl.getBoundingClientRect();
      left = Math.max(VIEWPORT_PAD, Math.min(x, window.innerWidth - rect.width - VIEWPORT_PAD));
      top = Math.max(VIEWPORT_PAD, Math.min(y, window.innerHeight - rect.height - VIEWPORT_PAD));
    }
    menuItems()[0]?.focus();

    const unregisterEscape = registerEscapeLayer('sidebar-chat-context-menu', () => onClose(true));
    const unlistenOutside = listenOutsideClick(
      () => [menuEl],
      () => onClose(false)
    );
    return () => {
      unregisterEscape();
      unlistenOutside();
    };
  });

  function handleKeydown(e: KeyboardEvent) {
    const items = menuItems();
    if (items.length === 0) return;
    const idx = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = -1;
    if (e.key === 'ArrowDown') next = (idx + 1) % items.length;
    else if (e.key === 'ArrowUp') next = (idx - 1 + items.length) % items.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = items.length - 1;
    else if (e.key === 'Tab') {
      e.preventDefault();
      onClose(true);
      return;
    } else return;
    e.preventDefault();
    items[next]?.focus();
  }
</script>

<div
  bind:this={menuEl}
  class="ctx-menu"
  role="menu"
  tabindex="-1"
  aria-label={`Actions for ${chat.title}`}
  style:left={`${left}px`}
  style:top={`${top}px`}
  onkeydown={handleKeydown}
>
  {#if chat.archived}
    <button type="button" role="menuitem" class="ctx-item" onclick={() => onAction('restore')}>
      <ArchiveRestore size={13} aria-hidden="true" />
      <span>Restore</span>
    </button>
  {:else}
    <button
      type="button"
      role="menuitem"
      class="ctx-item"
      disabled={active}
      onclick={() => onAction('beside')}
    >
      <Columns2 size={13} aria-hidden="true" />
      <span>
        {beside ? 'Close split view' : active ? 'Open beside (already open)' : 'Open beside'}
      </span>
    </button>
    <button type="button" role="menuitem" class="ctx-item" onclick={() => onAction('pin')}>
      <Pin size={13} aria-hidden="true" />
      <span>{chat.pinned ? 'Unpin' : 'Pin'}</span>
    </button>
    <button type="button" role="menuitem" class="ctx-item" onclick={() => onAction('rename')}>
      <Pencil size={13} aria-hidden="true" />
      <span>Rename</span>
      <span class="ctx-kbd"><Kbd size="xs">F2</Kbd></span>
    </button>
    <button type="button" role="menuitem" class="ctx-item" onclick={() => onAction('archive')}>
      <Archive size={13} aria-hidden="true" />
      <span>Archive</span>
    </button>
  {/if}
  <div class="ctx-sep" role="separator"></div>
  <button
    type="button"
    role="menuitem"
    class="ctx-item danger"
    class:confirming={confirmingDelete}
    onclick={() => onAction('delete')}
  >
    <Trash2 size={13} aria-hidden="true" />
    <span>{confirmingDelete ? 'Click again to delete permanently' : 'Delete…'}</span>
  </button>
</div>

<style>
  .ctx-menu {
    position: fixed;
    z-index: var(--z-dropdown);
    min-width: 180px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-pop);
    animation: ctx-in var(--motion-fast) var(--ease-out);
  }

  .ctx-menu:focus {
    outline: none;
  }

  .ctx-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    font-size: var(--text-sm);
    text-align: left;
  }

  .ctx-item:hover,
  .ctx-item:focus-visible {
    background: var(--bg-surface-hover);
    outline: none;
  }

  .ctx-item:focus-visible {
    box-shadow: inset 0 0 0 2px var(--focus-ring);
  }

  .ctx-item:disabled {
    color: var(--text-muted);
    cursor: default;
    background: transparent;
  }

  .ctx-item.danger {
    color: var(--danger);
  }

  .ctx-item.danger.confirming {
    background: var(--danger-fill);
    color: var(--text-on-danger);
  }

  .ctx-kbd {
    display: inline-flex;
    margin-left: auto;
  }

  .ctx-sep {
    height: 1px;
    margin: 3px 4px;
    background: var(--border-subtle);
  }

  @keyframes ctx-in {
    from {
      opacity: 0;
      transform: scale(0.98);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .ctx-menu {
      animation: none;
    }
  }
</style>
