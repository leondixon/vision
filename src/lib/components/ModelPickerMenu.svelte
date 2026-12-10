<script lang="ts">
  import { ChevronDown, Check, Sparkles, Cpu } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { getAntigravityModels } from '../models';

  interface Props {
    value?: string;
    onChange?: (modelId: string) => void;
    compact?: boolean;
  }

  let { value = undefined, onChange = undefined, compact = false }: Props = $props();

  let open = $state(false);
  let menuEl = $state<HTMLDivElement | null>(null);

  const selectedValue = $derived((value ?? store.composerModelOverride ?? 'neon').trim() || 'neon');

  interface ModelChoice {
    id: string;
    label: string;
    sub: string;
    group: 'tier' | 'antigravity' | 'claude';
  }

  const tierChoices: ModelChoice[] = [
    { id: 'neon', label: 'Neon', sub: 'Coding & autonomous builds', group: 'tier' },
    { id: 'hydrogen', label: 'Hydrogen', sub: 'Very easy & fast tasks', group: 'tier' }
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
      store.setComposerModelOverride(id);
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
    title={`Model for next turn: ${activeLabel}`}
    onclick={(e) => {
      e.stopPropagation();
      open = !open;
      if (open) {
        requestAnimationFrame(() => menuEl?.focus());
      }
    }}
  >
    <Sparkles size={11.5} class="mpm-ico" />
    <span class="mpm-label">{activeLabel}</span>
    <ChevronDown size={11} class="mpm-caret" />
  </button>

  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
      bind:this={menuEl}
      class="mpm-menu"
      role="menu"
      aria-label="Select model for this turn"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleMenuKeydown}
    >
      <div class="mpm-group-hdr">Recommended Tiers</div>
      {#each tierChoices as choice (choice.id)}
        {@const checked = selectedValue.toLowerCase() === choice.id}
        <button
          type="button"
          role="menuitemradio"
          aria-checked={checked}
          class="mpm-item"
          class:selected={checked}
          onclick={() => pick(choice.id)}
        >
          <span class="mpm-item-main">
            <span class="mpm-item-title">{choice.label}</span>
            <span class="mpm-item-sub">{choice.sub}</span>
          </span>
          {#if checked}
            <Check size={13} class="mpm-check" />
          {/if}
        </button>
      {/each}

      {#if agyChoices.length > 0}
        <div class="mpm-divider"></div>
        <div class="mpm-group-hdr">
          <Cpu size={10.5} />
          <span>Antigravity Models</span>
        </div>
        {#each agyChoices as choice (choice.id)}
          {@const checked = selectedValue === choice.id}
          <button
            type="button"
            role="menuitemradio"
            aria-checked={checked}
            class="mpm-item"
            class:selected={checked}
            onclick={() => pick(choice.id)}
          >
            <span class="mpm-item-main">
              <span class="mpm-item-title">{choice.label}</span>
              {#if choice.sub}
                <span class="mpm-item-sub">{choice.sub}</span>
              {/if}
            </span>
            {#if checked}
              <Check size={13} class="mpm-check" />
            {/if}
          </button>
        {/each}
      {/if}

      {#if claudeChoices.length > 0}
        <div class="mpm-divider"></div>
        <div class="mpm-group-hdr">
          <Cpu size={10.5} />
          <span>Claude Models</span>
        </div>
        {#each claudeChoices as choice (choice.id)}
          {@const checked = selectedValue === choice.id}
          <button
            type="button"
            role="menuitemradio"
            aria-checked={checked}
            class="mpm-item"
            class:selected={checked}
            onclick={() => pick(choice.id)}
          >
            <span class="mpm-item-main">
              <span class="mpm-item-title">{choice.label}</span>
              {#if choice.sub}
                <span class="mpm-item-sub">{choice.sub}</span>
              {/if}
            </span>
            {#if checked}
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
    flex-shrink: 0;
  }

  .mpm-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 110ms ease, border-color 110ms ease, color 110ms ease;
  }

  .mpm-trigger.compact {
    height: 24px;
    padding: 0 7px;
    font-size: 11px;
  }

  .mpm-trigger:hover,
  .mpm-trigger.open {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .mpm-trigger :global(.mpm-ico) {
    color: var(--accent-color, #5e6ad2);
    flex-shrink: 0;
  }

  .mpm-label {
    max-width: 130px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-trigger :global(.mpm-caret) {
    opacity: 0.65;
    flex-shrink: 0;
  }

  .mpm-menu {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 0;
    width: 264px;
    max-height: 320px;
    overflow-y: auto;
    padding: 5px;
    border-radius: 9px;
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-medium);
    box-shadow: 0 14px 40px rgba(0, 0, 0, 0.45);
    z-index: 420;
    outline: none;
  }

  .mpm-group-hdr {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 5px 8px 3px;
    font-size: 10px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .mpm-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 4px;
  }

  .mpm-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .mpm-item:hover,
  .mpm-item.selected {
    background: var(--bg-surface-hover);
  }

  .mpm-item-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .mpm-item-title {
    font-size: 12px;
    font-weight: 550;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-item-sub {
    font-size: 10.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-item :global(.mpm-check) {
    color: var(--accent-color, #5e6ad2);
    flex-shrink: 0;
  }
</style>
