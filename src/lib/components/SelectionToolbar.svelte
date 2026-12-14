<script lang="ts">
  import { Quote, MessagesSquare } from 'lucide-svelte';
  import { listenOutsideClick } from '../outsideClick';

  interface Props {
    top: number;
    left: number;
    onQuote: () => void;
    onSideChat: () => void;
    onDismiss?: () => void;
  }

  let { top, left, onQuote, onSideChat, onDismiss }: Props = $props();
  let toolbarEl = $state<HTMLDivElement | null>(null);

  $effect(() => {
    if (!onDismiss) return;
    return listenOutsideClick(
      () => [toolbarEl],
      () => onDismiss()
    );
  });

  const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform);
  const modLabel = isMac ? '⌘⇧' : 'Ctrl+Shift+';

  function toolbarButtons(): HTMLButtonElement[] {
    return toolbarEl ? Array.from(toolbarEl.querySelectorAll<HTMLButtonElement>('button')) : [];
  }

  $effect(() => {
    // Window-level so shortcuts work while focus is still in the selected transcript text.
    const onWindowKeydown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey) {
        if (e.code === 'KeyQ') {
          e.preventDefault();
          onQuote();
        } else if (e.code === 'KeyS') {
          e.preventDefault();
          onSideChat();
        }
        return;
      }
      if (e.altKey && e.key === 'ArrowDown' && !e.metaKey && !e.ctrlKey) {
        e.preventDefault();
        toolbarButtons()[0]?.focus();
      }
    };
    window.addEventListener('keydown', onWindowKeydown);
    return () => window.removeEventListener('keydown', onWindowKeydown);
  });

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onDismiss?.();
      return;
    }
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End') {
      const buttons = toolbarButtons();
      if (buttons.length === 0) return;
      e.preventDefault();
      const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
      let next: number;
      if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = buttons.length - 1;
      else {
        const delta = e.key === 'ArrowRight' ? 1 : -1;
        next = current < 0 ? 0 : (current + delta + buttons.length) % buttons.length;
      }
      buttons[next].focus();
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={toolbarEl}
  class="selection-toolbar"
  role="toolbar"
  tabindex="-1"
  aria-label="Selection actions (Alt+Down to focus)"
  aria-orientation="horizontal"
  style:top={`${top}px`}
  style:left={`${left}px`}
  onmousedown={(e) => e.preventDefault()}
  onkeydown={handleKeydown}
>
  <button
    type="button"
    class="sel-btn"
    onclick={onQuote}
    aria-label="Quote selected text in reply"
    aria-keyshortcuts="Meta+Shift+Q Control+Shift+Q"
    title={`Quote in reply (${modLabel}Q)`}
  >
    <Quote size={13} aria-hidden="true" />
    <span>Quote</span>
  </button>
  <span class="sel-sep" aria-hidden="true"></span>
  <button
    type="button"
    class="sel-btn accent"
    tabindex="-1"
    onclick={onSideChat}
    aria-label="Start a side chat about selected text"
    aria-keyshortcuts="Meta+Shift+S Control+Shift+S"
    title={`Start side chat (${modLabel}S)`}
  >
    <MessagesSquare size={13} aria-hidden="true" />
    <span>Side chat</span>
  </button>
</div>

<style>
  .selection-toolbar {
    position: absolute;
    z-index: 60;
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 4px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.42);
    user-select: none;
    animation: sel-pop-in 110ms ease-out;
  }

  @keyframes sel-pop-in {
    from {
      opacity: 0;
      transform: translateY(3px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .selection-toolbar {
      animation: none;
    }
  }

  .sel-sep {
    width: 1px;
    height: 16px;
    background: var(--border-subtle);
    margin: 0 2px;
  }

  .sel-btn {
    height: 26px;
    padding: 0 9px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 110ms ease, color 110ms ease;
  }

  .sel-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-strong);
  }

  .sel-btn.accent:hover {
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .sel-btn:focus-visible {
    outline: 2px solid var(--focus-ring, var(--accent-color));
    outline-offset: 1px;
  }
</style>
