<script lang="ts">
  import { MessageSquarePlus, Quote } from 'lucide-svelte';

  interface Props {
    container: HTMLElement | null | undefined;
    matchSelector?: string;
    ignoreSelector?: string;
    minLength?: number;
    disabled?: boolean;
    label?: string;
    icon?: 'quote' | 'comment';
    secondaryLabel?: string;
    onCommentSelection: (selectedText: string, anchorEl: HTMLElement | null) => void;
    onSecondaryAction?: (selectedText: string, anchorEl: HTMLElement | null) => void;
  }

  let {
    container,
    matchSelector = '',
    ignoreSelector = '',
    minLength = 3,
    disabled = false,
    label = 'Quote in chat',
    icon = 'quote',
    secondaryLabel,
    onCommentSelection,
    onSecondaryAction
  }: Props = $props();

  let visible = $state(false);
  let selectedText = $state('');
  let anchorEl = $state<HTMLElement | null>(null);
  let pos = $state<{ top: number; left: number; placeBelow: boolean }>({
    top: 0,
    left: 0,
    placeBelow: false
  });
  let pillEl: HTMLElement | undefined = $state();

  function nodeToElement(node: Node | null): HTMLElement | null {
    if (!node) return null;
    return node.nodeType === Node.ELEMENT_NODE
      ? (node as HTMLElement)
      : node.parentElement;
  }

  function isInsideIgnoredControl(node: Node | null): boolean {
    const el = nodeToElement(node);
    if (!el) return false;
    if (
      el.closest('input, textarea, select, [contenteditable="true"], [data-no-selection-comment]')
    ) {
      return true;
    }
    if (ignoreSelector && el.closest(ignoreSelector)) {
      return true;
    }
    return false;
  }

  function dismiss() {
    visible = false;
    selectedText = '';
    anchorEl = null;
  }

  function updateFromSelection() {
    if (disabled || !container || typeof window === 'undefined') {
      if (visible) dismiss();
      return;
    }

    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      if (visible) dismiss();
      return;
    }

    const cleaned = sel
      .toString()
      .replace(/\r\n/g, '\n')
      .split('\n')
      .map((line) => line.replace(/[ \t]+/g, ' ').trim())
      .filter(
        (line, idx, arr) =>
          line.length > 0 || (idx > 0 && idx < arr.length - 1 && arr[idx - 1].length > 0)
      )
      .join('\n')
      .trim();
    if (cleaned.replace(/\s+/g, '').length < minLength) {
      if (visible) dismiss();
      return;
    }

    const range = sel.getRangeAt(0);
    const startEl = nodeToElement(range.startContainer);
    const rawEndEl = nodeToElement(range.endContainer);
    // Triple-clicking the last paragraph of a block often sets endContainer to the next
    // sibling with endOffset === 0 (zero characters selected in that sibling).
    const endEl = range.endOffset === 0 && startEl ? startEl : rawEndEl;

    if (!startEl || !endEl || !container.contains(startEl) || !container.contains(endEl)) {
      if (visible) dismiss();
      return;
    }

    if (
      isInsideIgnoredControl(range.startContainer) ||
      (range.endOffset > 0 && isInsideIgnoredControl(range.endContainer))
    ) {
      if (visible) dismiss();
      return;
    }

    let matched: HTMLElement = startEl;
    if (matchSelector) {
      const startMatch = startEl.closest<HTMLElement>(matchSelector);
      const endMatch = endEl.closest<HTMLElement>(matchSelector);
      if (!startMatch || !endMatch || startMatch !== endMatch || !container.contains(startMatch)) {
        if (visible) dismiss();
        return;
      }
      matched = startMatch;
    }

    let rect = range.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) {
      const rects = Array.from(range.getClientRects()).find((r) => r.width > 0 || r.height > 0);
      if (!rects) {
        if (visible) dismiss();
        return;
      }
      rect = rects;
    }

    if (
      rect.bottom < 0 ||
      rect.top > window.innerHeight ||
      rect.right < 0 ||
      rect.left > window.innerWidth
    ) {
      if (visible) dismiss();
      return;
    }

    const placeBelow = rect.top < 54;
    const top = placeBelow
      ? Math.min(window.innerHeight - 40, rect.bottom + 8)
      : Math.max(12, rect.top - 8);
    const halfPill = secondaryLabel && onSecondaryAction ? 125 : 78;
    const left = Math.max(
      halfPill,
      Math.min(window.innerWidth - halfPill, rect.left + rect.width / 2)
    );

    selectedText = cleaned;
    anchorEl = matched;
    pos = { top, left, placeBelow };
    visible = true;
  }

  function triggerPrimary() {
    const text = selectedText;
    const target = anchorEl;
    if (!text) return;
    dismiss();
    if (typeof window !== 'undefined') {
      window.getSelection()?.removeAllRanges();
    }
    onCommentSelection(text, target);
  }

  function triggerSecondary() {
    const text = selectedText;
    const target = anchorEl;
    if (!text || !onSecondaryAction) return;
    dismiss();
    if (typeof window !== 'undefined') {
      window.getSelection()?.removeAllRanges();
    }
    onSecondaryAction(text, target);
  }

  $effect(() => {
    if (disabled || !container) {
      dismiss();
      return;
    }

    let rafId: number | null = null;
    let isPointerSelecting = false;

    const cancelScheduledUpdate = () => {
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
        rafId = null;
      }
    };

    const scheduleUpdate = () => {
      cancelScheduledUpdate();
      rafId = requestAnimationFrame(() => {
        rafId = null;
        if (!isPointerSelecting) {
          updateFromSelection();
        }
      });
    };

    const isInsidePill = (target: EventTarget | null) =>
      Boolean(pillEl && target instanceof Node && pillEl.contains(target));

    const handlePointerDown = (e: MouseEvent | PointerEvent) => {
      if (isInsidePill(e.target)) return;
      cancelScheduledUpdate();
      dismiss();
      if (e.button === 0) {
        isPointerSelecting = true;
      }
    };

    const handlePointerUp = (e: MouseEvent | PointerEvent) => {
      if (isInsidePill(e.target)) {
        isPointerSelecting = false;
        return;
      }
      const wasSelecting = isPointerSelecting;
      isPointerSelecting = false;
      if (wasSelecting || e.type === 'mouseup') {
        scheduleUpdate();
      }
    };

    const handlePointerCancelOrBlur = () => {
      if (!isPointerSelecting) return;
      isPointerSelecting = false;
      scheduleUpdate();
    };

    const handleKeyUp = (e: KeyboardEvent) => {
      if (isPointerSelecting || e.key === 'Escape') return;
      if (isInsideIgnoredControl(e.target as Node | null)) return;
      if (
        !e.shiftKey &&
        e.key !== 'ArrowLeft' &&
        e.key !== 'ArrowRight' &&
        e.key !== 'ArrowUp' &&
        e.key !== 'ArrowDown' &&
        e.key !== 'Home' &&
        e.key !== 'End' &&
        !(e.metaKey || e.ctrlKey)
      ) {
        return;
      }
      scheduleUpdate();
    };

    const handleSelectionChange = () => {
      if (isPointerSelecting) {
        cancelScheduledUpdate();
        if (visible) dismiss();
        return;
      }
      const sel = typeof window !== 'undefined' ? window.getSelection() : null;
      if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
        cancelScheduledUpdate();
        if (visible) dismiss();
      }
    };

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && visible) {
        e.preventDefault();
        e.stopPropagation();
        dismiss();
      }
    };

    const handleScrollOrResize = () => {
      if (visible && !isPointerSelecting) {
        scheduleUpdate();
      }
    };

    document.addEventListener('pointerdown', handlePointerDown);
    window.addEventListener('pointerup', handlePointerUp);
    window.addEventListener('pointercancel', handlePointerCancelOrBlur);
    window.addEventListener('blur', handlePointerCancelOrBlur);
    document.addEventListener('keyup', handleKeyUp);
    document.addEventListener('selectionchange', handleSelectionChange);
    document.addEventListener('keydown', handleKeyDown, true);
    window.addEventListener('scroll', handleScrollOrResize, { capture: true, passive: true });
    window.addEventListener('resize', handleScrollOrResize, { passive: true });

    return () => {
      cancelScheduledUpdate();
      document.removeEventListener('pointerdown', handlePointerDown);
      window.removeEventListener('pointerup', handlePointerUp);
      window.removeEventListener('pointercancel', handlePointerCancelOrBlur);
      window.removeEventListener('blur', handlePointerCancelOrBlur);
      document.removeEventListener('keyup', handleKeyUp);
      document.removeEventListener('selectionchange', handleSelectionChange);
      document.removeEventListener('keydown', handleKeyDown, true);
      window.removeEventListener('scroll', handleScrollOrResize, true);
      window.removeEventListener('resize', handleScrollOrResize);
    };
  });
</script>

{#if visible}
  <div
    bind:this={pillEl}
    role="toolbar"
    aria-label="Text selection actions"
    class="selection-comment-pill"
    class:is-below={pos.placeBelow}
    style={`top: ${pos.top}px; left: ${pos.left}px;`}
  >
    <button
      type="button"
      class="scp-btn"
      aria-label={label}
      onmousedown={(e) => e.preventDefault()}
      onclick={triggerPrimary}
    >
      {#if icon === 'quote'}
        <Quote size={12.5} aria-hidden="true" />
      {:else}
        <MessageSquarePlus size={13} aria-hidden="true" />
      {/if}
      <span>{label}</span>
    </button>
    {#if secondaryLabel && onSecondaryAction}
      <span class="scp-div" aria-hidden="true"></span>
      <button
        type="button"
        class="scp-btn is-secondary"
        aria-label={secondaryLabel}
        onmousedown={(e) => e.preventDefault()}
        onclick={triggerSecondary}
      >
        <MessageSquarePlus size={12.5} aria-hidden="true" />
        <span>{secondaryLabel}</span>
      </button>
    {/if}
  </div>
{/if}

<style>
  .selection-comment-pill {
    position: fixed;
    z-index: 950;
    transform: translate(-50%, -100%);
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    animation: selection-pill-in 0.12s ease-out;
  }

  .selection-comment-pill.is-below {
    transform: translate(-50%, 0);
  }

  .scp-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 10px;
    border-radius: 999px;
    border: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease;
  }

  .scp-btn.is-secondary {
    color: var(--text-secondary);
  }

  .scp-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .scp-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .scp-div {
    width: 1px;
    height: 14px;
    background: var(--border-subtle);
    flex-shrink: 0;
  }

  :global(:root[data-theme="light"]) .selection-comment-pill {
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.12);
  }

  @keyframes selection-pill-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }
</style>
