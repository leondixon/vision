<script lang="ts">
  import { ChevronDown, Check, Sparkles, Cpu } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { getAntigravityModels } from '../models';

  interface Props {
    value?: string;
    onChange?: (modelId: string) => void;
    compact?: boolean;
    placement?: 'up' | 'down';
  }

  let {
    value = undefined,
    onChange = undefined,
    compact = false,
    placement = 'up'
  }: Props = $props();

  let open = $state(false);
  let menuEl = $state<HTMLDivElement | null>(null);

  const selectedValue = $derived((value ?? store.activeModel ?? 'neon').trim() || 'neon');

  interface ModelChoice {
    id: string;
    label: string;
    sub: string;
    group: 'tier' | 'antigravity' | 'claude';
  }

  const tierChoices: ModelChoice[] = [
    { id: 'neon', label: 'Neon', sub: 'Coding & deep reasoning', group: 'tier' },
    { id: 'hydrogen', label: 'Hydrogen', sub: 'Fast & lightweight', group: 'tier' }
  ];

  const agyChoices = $derived.by((): ModelChoice[] => {
    const models = getAntigravityModels(store.providerModels)?.models ?? [];
    const seen = new Set(['neon', 'hydrogen']);
    const out: ModelChoice[] = [];
    for (const m of models) {
      const id = m.id.trim();
      if (!id || seen.has(id.toLowerCase())) continue;
      seen.add(id.toLowerCase());
      out.push({
        id,
        label: m.name || id,
        sub: id !== (m.name || '') ? id : 'Antigravity ACP',
        group: 'antigravity'
      });
    }
    return out;
  });

  const claudeChoices = $derived.by((): ModelChoice[] => {
    const models = store.providerModels?.claude_code?.models ?? [];
    const out: ModelChoice[] = [];
    for (const m of models) {
      const id = m.id.trim();
      if (!id) continue;
      out.push({
        id,
        label: m.name || id,
        sub: id !== (m.name || '') ? id : 'Claude Code',
        group: 'claude'
      });
    }
    return out;
  });

  const activeLabel = $derived.by(() => {
    const lower = selectedValue.toLowerCase();
    if (lower === 'neon') return 'Neon';
    if (lower === 'hydrogen') return 'Hydrogen';
    const agy = agyChoices.find((c) => c.id === selectedValue);
    if (agy) return agy.label;
    const claude = claudeChoices.find((c) => c.id === selectedValue);
    if (claude) return claude.label;
    return selectedValue;
  });

  function pick(id: string) {
    if (onChange) {
      onChange(id);
    } else {
      void store.setModel(id);
    }
    open = false;
  }

  function handleWindowClick() {
    if (open) open = false;
  }

  function handleMenuKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      open = false;
    }
  }
</script>

<svelte:window onclick={handleWindowClick} />

<div class="mpm-anchor">
  <button
    type="button"
    class="mpm-trigger"
    class:compact
    class:open
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label={`Model: ${activeLabel}`}
    title={`Model: ${activeLabel}`}
    onclick={(e) => {
      e.stopPropagation();
      open = !open;
      if (open) {
        requestAnimationFrame(() => menuEl?.focus());
      }
    }}
  >
    <Sparkles size={12} class="mpm-ico" />
    <span class="mpm-label">{activeLabel}</span>
    <ChevronDown size={11} class="mpm-caret" />
  </button>

  {#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={menuEl}
      class="mpm-menu"
      class:down={placement === 'down'}
      role="menu"
      aria-label="Select model"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleMenuKeydown}
    >
      <div class="mpm-section-title">Quick Tiers</div>
      {#each tierChoices as c (c.id)}
        <button
          type="button"
          class="mpm-item"
          class:active={selectedValue.toLowerCase() === c.id}
          role="menuitemradio"
          aria-checked={selectedValue.toLowerCase() === c.id}
          onclick={() => pick(c.id)}
        >
          <span class="mpm-item-main">
            <span class="mpm-item-label">{c.label}</span>
            <span class="mpm-item-sub">{c.sub}</span>
          </span>
          {#if selectedValue.toLowerCase() === c.id}
            <Check size={13} class="mpm-check" />
          {/if}
        </button>
      {/each}

      {#if agyChoices.length > 0}
        <div class="mpm-sep"></div>
        <div class="mpm-section-title">
          <Sparkles size={10} /> Antigravity ACP
        </div>
        {#each agyChoices as c (c.id)}
          <button
            type="button"
            class="mpm-item"
            class:active={selectedValue === c.id}
            role="menuitemradio"
            aria-checked={selectedValue === c.id}
            onclick={() => pick(c.id)}
          >
            <span class="mpm-item-main">
              <span class="mpm-item-label">{c.label}</span>
              <span class="mpm-item-sub">{c.sub}</span>
            </span>
            {#if selectedValue === c.id}
              <Check size={13} class="mpm-check" />
            {/if}
          </button>
        {/each}
      {/if}

      {#if claudeChoices.length > 0}
        <div class="mpm-sep"></div>
        <div class="mpm-section-title">
          <Cpu size={10} /> Claude Code
        </div>
        {#each claudeChoices as c (c.id)}
          <button
            type="button"
            class="mpm-item"
            class:active={selectedValue === c.id}
            role="menuitemradio"
            aria-checked={selectedValue === c.id}
            onclick={() => pick(c.id)}
          >
            <span class="mpm-item-main">
              <span class="mpm-item-label">{c.label}</span>
              <span class="mpm-item-sub">{c.sub}</span>
            </span>
            {#if selectedValue === c.id}
              <Check size={13} class="mpm-check" />
            {/if}
          </button>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .mpm-anchor {
    position: relative;
    display: inline-flex;
  }

  .mpm-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 9px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease;
    max-width: 210px;
  }

  .mpm-trigger.compact {
    height: 25px;
    padding: 0 8px;
    font-size: 11.5px;
  }

  .mpm-trigger:hover,
  .mpm-trigger.open {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .mpm-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-trigger :global(.mpm-ico) {
    color: var(--accent-color);
    flex-shrink: 0;
  }

  .mpm-trigger :global(.mpm-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .mpm-menu {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 0;
    min-width: 250px;
    max-width: 310px;
    max-height: 360px;
    overflow-y: auto;
    padding: 6px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
    z-index: 200;
    outline: none;
  }

  .mpm-menu.down {
    bottom: auto;
    top: calc(100% + 6px);
    left: auto;
    right: 0;
  }

  .mpm-section-title {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px 3px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .mpm-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 5px 4px;
  }

  .mpm-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 7px;
    background: transparent;
    border: none;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition: background 0.1s ease;
  }

  .mpm-item:hover {
    background: var(--bg-surface-hover);
  }

  .mpm-item.active {
    background: var(--accent-soft);
  }

  .mpm-item-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 1px;
  }

  .mpm-item-label {
    font-size: 12.5px;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-item-sub {
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-item :global(.mpm-check) {
    color: var(--accent-color);
    flex-shrink: 0;
  }
</style>
