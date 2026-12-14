/**
 * Shared outside-click helper for popovers, menus, and floating toolbars.
 *
 * Uses capture-phase `pointerdown` and `click` listeners on `window` so that
 * clicking ANY element outside the popup closes it — even when the clicked
 * element (e.g. a textarea, sidebar action button, or markdown control) calls
 * `event.stopPropagation()` in the bubble phase.
 */

export type ContainableElement = {
  contains: (node: Node | null) => boolean;
};

export function isTargetInsideAny(
  target: EventTarget | null,
  elements: ReadonlyArray<ContainableElement | null | undefined>
): boolean {
  if (!target || typeof Node === 'undefined' || !(target instanceof Node)) {
    return false;
  }
  for (const el of elements) {
    if (el && el.contains(target)) {
      return true;
    }
  }
  return false;
}

export interface OutsideClickTarget {
  addEventListener: (
    type: string,
    listener: EventListener,
    options?: boolean | AddEventListenerOptions
  ) => void;
  removeEventListener: (
    type: string,
    listener: EventListener,
    options?: boolean | EventListenerOptions
  ) => void;
}

/**
 * Subscribe to capture-phase outside pointer/click events.
 * Returns a cleanup function suitable for returning from a Svelte `$effect`.
 */
export function listenOutsideClick(
  getInsideElements: () => ReadonlyArray<ContainableElement | null | undefined>,
  onOutside: (event: Event) => void,
  eventTarget: OutsideClickTarget | null = typeof window !== 'undefined' ? window : null
): () => void {
  if (!eventTarget) return () => {};

  const handler: EventListener = (event) => {
    const target = event.target;
    // Ignore detached targets (e.g. an inner element removed on pointerdown).
    if (target instanceof Node && !target.isConnected) {
      return;
    }
    if (isTargetInsideAny(target, getInsideElements())) {
      return;
    }
    onOutside(event);
  };

  eventTarget.addEventListener('pointerdown', handler, true);
  eventTarget.addEventListener('click', handler, true);

  return () => {
    eventTarget.removeEventListener('pointerdown', handler, true);
    eventTarget.removeEventListener('click', handler, true);
  };
}
