<script lang="ts">
  import { MessageSquarePlus } from 'lucide-svelte';

  interface Props {
    container: HTMLElement | null | undefined;
    matchSelector?: string;
    minLength?: number;
    disabled?: boolean;
    onCommentSelection: (selectedText: string, anchorEl: HTMLElement | null) => void;
  }

  let {
    container,
    matchSelector = '',
    minLength = 3,
    disabled = false,
    onCommentSelection
  }: Props = $props();

  let visible = $state(false);
  let selectedText = $state('');
  let anchorEl = $state<HTMLElement | null>(null);
  let pos = $state<{ top: number; left: number; placeBelow: boolean }>({
    top: 0,
    left: 0,
    placeBelow: false
  });
  let pillEl: HTMLButtonElement | undefined = $state();

  function nodeToElement(node: Node | null): HTMLElement | null {
    if (!node) return null;
    return node.nodeType === Node.ELEMENT_NODE
      ? (node as HTMLElement)
      : node.parentElement;
  }

  function isInsideIgnoredControl(node: Node | null): boolean {
    const el = nodeToElement(node);
    if (!el) return false;
    return Boolean(
      el.closest('input, textarea, select, [contenteditable="true"], [data-no-selection-comment]')
    );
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

    const cleaned = sel.toString().replace(/\s+/g, ' ').trim();
    if (cleaned.length < minLength) {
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

    let matched: HTMLElement = container;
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
    const halfPill = 72;
    const left = Math.max(
      halfPill,
      Math.min(window.innerWidth - halfPill, rect.left + rect.width / 2)
    );

    selectedText = cleaned;
    anchorEl = matched;
    pos = { top, left, placeBelow };
    visible = true;
  }

  function triggerComment() {
    const text = selectedText;
    const target = anchorEl;
    if (!text) return;
    dismiss();
    if (typeof window !== 'undefined') {
      window.getSelection()?.removeAllRanges();
    }
    onCommentSelection(text, target);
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
  <button
    bind:this={pillEl}
    type="button"
    class="selection-comment-pill"
    class:is-below={pos.placeBelow}
    style={`top: ${pos.top}px; left: ${pos.left}px;`}
    aria-label="Add comment on highlighted text"
    onmousedown={(e) => e.preventDefault()}
    onclick={triggerComment}
  >
    <MessageSquarePlus size={13} aria-hidden="true" />
    <span>Add comment</span>
  </button>
{/if}

<style>
  .selection-comment-pill {
    position: fixed;
    z-index: 950;
    transform: translate(-50%, -100%);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 500;
    line-height: 1;
    white-space: nowrap;
    cursor: pointer;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.28);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    transition: background-color 0.14s ease, border-color 0.14s ease, transform 0.12s ease;
    animation: selection-pill-in 0.12s ease-out;
  }

  .selection-comment-pill.is-below {
    transform: translate(-50%, 0);
  }

  .selection-comment-pill:hover {
    background: var(--bg-surface-hover);
    border-color: var(--text-muted);
  }

  .selection-comment-pill:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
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
