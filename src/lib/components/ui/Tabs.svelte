<script lang="ts" generics="T extends string">
  import Badge from './Badge.svelte';
  import { tabId, tabPanelId, type BadgeTone, type TabBadgeTone, type TabItem } from './types';

  interface Props {
    tabs: TabItem<T>[];
    active: T;
    onSelect: (id: T) => void;
    ariaLabel: string;
    /** Tab buttons get `${idPrefix}-tab-${id}`; give panels `tabPanelId(idPrefix, id)`. */
    idPrefix: string;
    compact?: boolean;
    scrollable?: boolean;
    variant?: 'underline' | 'pill';
  }

  let {
    tabs,
    active,
    onSelect,
    ariaLabel,
    idPrefix,
    compact = false,
    scrollable = false,
    variant = 'underline'
  }: Props = $props();

  const buttons: (HTMLButtonElement | null)[] = $state([]);
  let listEl = $state<HTMLDivElement | null>(null);

  const activeIndex = $derived(tabs.findIndex((t) => t.id === active));
  const tabStopIndex = $derived(activeIndex === -1 ? 0 : activeIndex);

  const BADGE_TONE: Record<TabBadgeTone, BadgeTone> = {
    neutral: 'neutral',
    accent: 'accent',
    danger: 'danger',
    live: 'success'
  };

  // Scroll only the tablist itself; scrollIntoView would also scroll every scrollable ancestor.
  $effect(() => {
    const btn = buttons[activeIndex];
    if (!scrollable || !listEl || !btn) return;
    const start = btn.offsetLeft;
    const end = start + btn.offsetWidth;
    if (start < listEl.scrollLeft) listEl.scrollLeft = start;
    else if (end > listEl.scrollLeft + listEl.clientWidth) listEl.scrollLeft = end - listEl.clientWidth;
  });

  function handleKeydown(e: KeyboardEvent, index: number) {
    const n = tabs.length;
    let target: number | null = null;
    if (e.key === 'ArrowRight') target = (index + 1) % n;
    else if (e.key === 'ArrowLeft') target = (index - 1 + n) % n;
    else if (e.key === 'Home') target = 0;
    else if (e.key === 'End') target = n - 1;
    if (target === null) return;
    e.preventDefault();
    buttons[target]?.focus();
    if (tabs[target].id !== active) onSelect(tabs[target].id);
  }
</script>

<div
  bind:this={listEl}
  class={['ui-tabs', `ui-tabs-${variant}`, { compact, scrollable }]}
  role="tablist"
  aria-label={ariaLabel}
>
  {#each tabs as tab, index (tab.id)}
    {@const selected = tab.id === active}
    <button
      bind:this={buttons[index]}
      id={tabId(idPrefix, tab.id)}
      type="button"
      role="tab"
      class="ui-tab"
      class:selected
      aria-selected={selected}
      aria-controls={selected ? tabPanelId(idPrefix, tab.id) : undefined}
      tabindex={index === tabStopIndex ? 0 : -1}
      title={tab.title}
      onclick={() => {
        if (!selected) onSelect(tab.id);
      }}
      onkeydown={(e) => handleKeydown(e, index)}
    >
      {#if tab.icon}
        <span class="ui-tab-icon" aria-hidden="true">{@render tab.icon()}</span>
      {/if}
      <span class="ui-tab-label">{tab.label}</span>
      {#if tab.badge !== undefined && tab.badge !== ''}
        {@const tone = tab.badgeTone ?? 'neutral'}
        <Badge size="xs" pill tone={BADGE_TONE[tone]} dot={tone === 'live'} pulse={tone === 'live'}>
          {tab.badge}
        </Badge>
      {/if}
      {#if tab.dot}
        <span class="ui-tab-dot" aria-hidden="true"></span>
        <span class="sr-only">(updated)</span>
      {/if}
    </button>
  {/each}
</div>

<style>
  .ui-tabs {
    display: flex;
    align-items: stretch;
    gap: 2px;
    min-width: 0;
  }

  .ui-tabs.scrollable {
    position: relative;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
  }

  .ui-tabs.scrollable::-webkit-scrollbar {
    display: none;
  }

  .ui-tabs-underline {
    gap: 4px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .ui-tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    min-width: 0;
    height: 30px;
    padding: 0 10px;
    border: 1px solid transparent;
    color: var(--text-secondary);
    font-size: var(--text-base);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color var(--dur-fast) ease,
      color var(--dur-fast) ease;
  }

  .ui-tabs.compact .ui-tab {
    height: 24px;
    padding: 0 8px;
    gap: 4px;
    font-size: var(--text-sm);
  }

  .ui-tab:hover {
    color: var(--text-primary);
  }

  .ui-tab.selected {
    color: var(--text-strong);
  }

  .ui-tab:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .ui-tabs-underline .ui-tab {
    padding: 0 4px;
    margin-bottom: -1px;
  }

  .ui-tabs-underline .ui-tab::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    bottom: -1px;
    height: 2px;
    border-radius: 999px;
    background: transparent;
    transition: background-color var(--dur-fast) ease;
  }

  .ui-tabs-underline .ui-tab.selected::after {
    background: var(--accent-color);
  }

  .ui-tabs-pill .ui-tab {
    border-radius: var(--radius-sm);
  }

  .ui-tabs-pill .ui-tab:hover:not(.selected) {
    background: var(--bg-surface-hover);
  }

  .ui-tabs-pill .ui-tab.selected {
    background: var(--bg-surface-active);
    border-color: var(--border-subtle);
  }

  .ui-tab-icon {
    display: inline-flex;
    flex: none;
  }

  .ui-tab-label {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ui-tab-dot {
    width: 6px;
    height: 6px;
    flex: none;
    border-radius: 50%;
    background: var(--unread-dot);
  }

  @media (prefers-reduced-motion: reduce) {
    .ui-tab,
    .ui-tab::after {
      transition: none;
    }
  }
</style>
