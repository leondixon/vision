import type { Snippet } from 'svelte';

export type BadgeTone = 'neutral' | 'accent' | 'success' | 'warning' | 'danger' | 'muted';

export interface SegmentedOption<T extends string = string> {
  value: T;
  label: string;
  /** Any CSS color/background value, e.g. `var(--accent-color)`. */
  swatch?: string;
  title?: string;
  badge?: string | number;
  disabled?: boolean;
}

export type TabBadgeTone = 'neutral' | 'accent' | 'danger' | 'live';

export interface TabItem<T extends string = string> {
  id: T;
  label: string;
  title?: string;
  badge?: string | number;
  badgeTone?: TabBadgeTone;
  dot?: boolean;
  icon?: Snippet;
}

/** DOM id of the tab button rendered by `Tabs` for `id`. */
export function tabId(idPrefix: string, id: string): string {
  return `${idPrefix}-tab-${id}`;
}

/** DOM id consumers must give the matching `role="tabpanel"` element. */
export function tabPanelId(idPrefix: string, id: string): string {
  return `${idPrefix}-panel-${id}`;
}
