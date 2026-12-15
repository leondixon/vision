export const SIDEBAR_DEFAULT_WIDTH = 248;
export const SIDEBAR_MIN_WIDTH = 180;
export const SIDEBAR_MAX_WIDTH = 480;
export const SIDEBAR_STORAGE_KEY = 'clankers.sidebarWidth';

export const DRAWER_DEFAULT_WIDTH = 360;
export const DRAWER_MIN_WIDTH = 280;
export const DRAWER_MAX_WIDTH = 960;
export const DRAWER_STORAGE_KEY = 'clankers.contextDrawerWidth';

export const MIN_MAIN_WIDTH = 320;

/** Below this chat width (excluding a docked drawer) the split view stacks its panes vertically. */
export const SPLIT_STACK_BELOW = 720;

export type PanelSide = 'left' | 'right';

export function clampPanelWidth(value: number, min: number, max: number): number {
  const effectiveMax = Math.max(min, max);
  const rounded = Math.round(value);
  if (!Number.isFinite(rounded)) return min;
  return Math.min(effectiveMax, Math.max(min, rounded));
}

export function computeDragWidth(
  startWidth: number,
  deltaX: number,
  side: PanelSide,
  min: number,
  max: number
): number {
  const raw = side === 'left' ? startWidth + deltaX : startWidth - deltaX;
  return clampPanelWidth(raw, min, max);
}

export function computeKeyResizeWidth(
  currentWidth: number,
  key: string,
  shiftKey: boolean,
  side: PanelSide,
  min: number,
  max: number,
  defaultWidth: number
): number | null {
  const step = shiftKey ? 48 : 16;

  if (key === 'ArrowRight') {
    const raw = side === 'left' ? currentWidth + step : currentWidth - step;
    return clampPanelWidth(raw, min, max);
  }
  if (key === 'ArrowLeft') {
    const raw = side === 'left' ? currentWidth - step : currentWidth + step;
    return clampPanelWidth(raw, min, max);
  }
  if (key === 'Home') {
    return clampPanelWidth(min, min, max);
  }
  if (key === 'End') {
    return clampPanelWidth(max, min, max);
  }
  if (key === 'Enter') {
    return clampPanelWidth(defaultWidth, min, max);
  }

  return null;
}

export interface SplitLayout {
  stacked: boolean;
  /** Extra width the primary pane takes so its docked drawer doesn't squeeze its chat column. */
  primaryExtra: number;
}

/** `dockedDrawerWidth` is 0 when the drawer is closed or floating over the chat. */
export function computeSplitLayout(mainWidth: number, dockedDrawerWidth: number): SplitLayout {
  const reserve =
    dockedDrawerWidth > 0 ? clampPanelWidth(dockedDrawerWidth, DRAWER_MIN_WIDTH, DRAWER_MAX_WIDTH) : 0;
  const stacked = mainWidth - reserve < SPLIT_STACK_BELOW;
  return { stacked, primaryExtra: stacked ? 0 : reserve };
}

export function loadPanelWidth(
  storageKey: string,
  defaultWidth: number,
  min: number,
  max: number
): number {
  try {
    if (typeof localStorage === 'undefined') return defaultWidth;
    const raw = localStorage.getItem(storageKey);
    if (raw === null || raw.trim() === '') return defaultWidth;
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return defaultWidth;
    return clampPanelWidth(parsed, min, max);
  } catch {
    return defaultWidth;
  }
}

export function savePanelWidth(storageKey: string, width: number): void {
  try {
    if (typeof localStorage === 'undefined') return;
    localStorage.setItem(storageKey, String(Math.round(width)));
  } catch {
    // ignore storage errors
  }
}
