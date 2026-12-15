<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    clampPanelWidth,
    computeDragWidth,
    computeKeyResizeWidth,
    type PanelSide
  } from '../panelResize';

  interface Props {
    label: string;
    side: PanelSide;
    value: number;
    min: number;
    max?: number;
    defaultValue: number;
    getEffectiveMax?: () => number;
    onChange: (nextWidth: number) => void;
    onCommit?: (finalWidth: number) => void;
    insetTop?: number;
    insetBottom?: number;
  }

  let {
    label,
    side,
    value,
    min,
    max = Number.POSITIVE_INFINITY,
    defaultValue,
    getEffectiveMax,
    onChange,
    onCommit,
    insetTop = 0,
    insetBottom = 0
  }: Props = $props();

  let dragging = $state(false);
  let activeCleanup: (() => void) | null = null;
  let viewportWidth = $state(typeof window !== 'undefined' ? window.innerWidth : 0);

  // getEffectiveMax usually reads layout widths, which aren't reactive; re-derive on window resize.
  const ariaValueMax = $derived.by(() => {
    void viewportWidth;
    const resolved = effectiveMax();
    return Number.isFinite(resolved) ? Math.round(resolved) : undefined;
  });

  function effectiveMax(): number {
    const dynamicMax = getEffectiveMax ? getEffectiveMax() : max;
    return Math.max(min, Math.min(max, dynamicMax));
  }

  function handlePointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();

    activeCleanup?.();

    const target = e.currentTarget as HTMLElement;
    const pointerId = e.pointerId;
    const startX = e.clientX;
    const dragMax = effectiveMax();
    const initialWidth = value;
    const startWidth = clampPanelWidth(value, min, dragMax);
    let lastWidth = startWidth;
    let finished = false;

    dragging = true;
    document.documentElement.classList.add('is-resizing-col');

    try {
      target.setPointerCapture?.(pointerId);
    } catch {
      // ignore synthetic events
    }

    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key !== 'Escape') return;
      ev.preventDefault();
      ev.stopImmediatePropagation();
      // Restore the pre-drag width without committing: storage still holds initialWidth.
      if (lastWidth !== initialWidth) onChange(initialWidth);
      cleanup(false);
    };

    const onPointerMove = (ev: PointerEvent) => {
      const next = computeDragWidth(startWidth, ev.clientX - startX, side, min, dragMax);
      if (next !== lastWidth) {
        lastWidth = next;
        onChange(next);
      }
    };

    const cleanup = (commit: boolean) => {
      if (finished) return;
      finished = true;
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerEnd);
      window.removeEventListener('pointercancel', onPointerEnd);
      window.removeEventListener('keydown', onKeyDown, true);
      document.documentElement.classList.remove('is-resizing-col');
      try {
        if (target.hasPointerCapture?.(pointerId)) {
          target.releasePointerCapture(pointerId);
        }
      } catch {
        // ignore
      }
      dragging = false;
      activeCleanup = null;
      if (commit) {
        onCommit?.(lastWidth);
      }
    };

    const onPointerEnd = () => cleanup(true);

    activeCleanup = () => cleanup(false);

    window.addEventListener('pointermove', onPointerMove);
    window.addEventListener('pointerup', onPointerEnd);
    window.addEventListener('pointercancel', onPointerEnd);
    window.addEventListener('keydown', onKeyDown, true);
  }

  function handleReset() {
    const next = clampPanelWidth(defaultValue, min, effectiveMax());
    onChange(next);
    onCommit?.(next);
  }

  function handleKeydown(e: KeyboardEvent) {
    const next = computeKeyResizeWidth(
      value,
      e.key,
      e.shiftKey,
      side,
      min,
      effectiveMax(),
      defaultValue
    );
    if (next === null) return;
    e.preventDefault();
    onChange(next);
    onCommit?.(next);
  }

  onDestroy(() => {
    activeCleanup?.();
  });
</script>

<svelte:window bind:innerWidth={viewportWidth} />

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="resize-handle"
  class:dragging
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuenow={Math.round(value)}
  aria-valuemin={min}
  aria-valuemax={ariaValueMax}
  tabindex="0"
  title={`${label} (drag to resize, Esc to cancel, double-click to reset)`}
  onpointerdown={handlePointerDown}
  ondblclick={handleReset}
  onkeydown={handleKeydown}
>
  <span
    class="resize-handle-line"
    style:top={insetTop ? `${insetTop}px` : undefined}
    style:bottom={insetBottom ? `${insetBottom}px` : undefined}
  ></span>
</div>

<style>
  .resize-handle {
    position: relative;
    width: 10px;
    margin-left: -5px;
    margin-right: -5px;
    flex-shrink: 0;
    align-self: stretch;
    cursor: col-resize;
    z-index: 25;
    touch-action: none;
    -webkit-app-region: no-drag;
    outline: none;
  }

  .resize-handle-line {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 50%;
    transform: translateX(-50%);
    width: 2px;
    border-radius: 2px;
    background: transparent;
    pointer-events: none;
    transition: background-color var(--motion-fast) ease;
  }

  .resize-handle:hover .resize-handle-line {
    background: var(--border-medium);
  }

  .resize-handle.dragging .resize-handle-line,
  .resize-handle:focus-visible .resize-handle-line {
    background: var(--focus-ring);
  }
</style>
