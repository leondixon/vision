const FOCUSABLE_SELECTOR = [
  'a[href]',
  'button:not([disabled])',
  'input:not([disabled]):not([type="hidden"])',
  'select:not([disabled])',
  'textarea:not([disabled])',
  'summary',
  '[tabindex]:not([tabindex="-1"])'
].join(', ');

function getFocusableElements(container: HTMLElement): HTMLElement[] {
  return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR)).filter(
    (el) => el.offsetParent !== null || el.getClientRects().length > 0
  );
}

/**
 * Svelte action for accessible modal dialogs:
 * - Moves focus into the dialog on mount (unless already inside)
 * - Traps Tab / Shift+Tab within the dialog
 * - Restores focus to the previously focused element on destroy
 */
export function focusTrap(node: HTMLElement) {
  const previouslyFocused = document.activeElement as HTMLElement | null;

  requestAnimationFrame(() => {
    if (!node.isConnected) return;
    if (node.contains(document.activeElement)) return;
    const focusables = getFocusableElements(node);
    const target = focusables[0] ?? node;
    target.focus();
  });

  function handleKeydown(e: KeyboardEvent) {
    if (e.key !== 'Tab') return;
    const focusables = getFocusableElements(node);
    if (focusables.length === 0) {
      e.preventDefault();
      node.focus();
      return;
    }
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement as HTMLElement | null;

    if (e.shiftKey) {
      if (!active || active === first || !node.contains(active)) {
        e.preventDefault();
        last.focus();
      }
    } else if (!active || active === last || !node.contains(active)) {
      e.preventDefault();
      first.focus();
    }
  }

  node.addEventListener('keydown', handleKeydown);

  return {
    destroy() {
      node.removeEventListener('keydown', handleKeydown);
      if (previouslyFocused && previouslyFocused.isConnected) {
        requestAnimationFrame(() => previouslyFocused.focus());
      }
    }
  };
}
