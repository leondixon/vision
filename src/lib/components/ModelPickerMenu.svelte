<script lang="ts">
  import { ChevronDown, Check, Shield, Zap } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import {
    buildModelFamiliesForAgent,
    findFamilyForModel,
    parseModelEffort,
    resolveEffortForModel,
    resolveModelForEffort,
    type EffortVariant,
    type ModelFamily
  } from '../models';
  import { getPermissionModesForAgent, resolveActivePermissionMode } from '../permissions';

  interface Props {
    value?: string;
    onChange?: (modelId: string) => void;
    compact?: boolean;
    placement?: 'up' | 'down';
    showSubscription?: boolean;
    showPermissions?: boolean;
  }

  let {
    value = undefined,
    onChange = undefined,
    compact = false,
    placement = 'up',
    showSubscription = true,
    showPermissions = true
  }: Props = $props();

  let open = $state(false);
  let search = $state('');
  let highlightedIndex = $state(0);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let menuEl = $state<HTMLDivElement | null>(null);
  let popoverStyle = $state('');

  const POPOVER_WIDTH = 296;
  const EDGE_PAD = 10;

  function updatePopoverPosition() {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));
    const left = Math.max(EDGE_PAD, Math.min(vw - width - EDGE_PAD, rect.right - width));
    const parts = [`left: ${Math.round(left)}px`, `width: ${Math.round(width)}px`];
    if (placement === 'down') {
      const top = Math.round(rect.bottom + 8);
      const maxHeight = Math.max(180, Math.floor(vh - top - EDGE_PAD));
      parts.push(`top: ${top}px`, `max-height: ${maxHeight}px`);
    } else {
      const bottom = Math.round(vh - rect.top + 10);
      const maxHeight = Math.max(180, Math.floor(rect.top - 10 - EDGE_PAD));
      parts.push(`bottom: ${bottom}px`, `max-height: ${maxHeight}px`);
    }
    popoverStyle = parts.join('; ');
  }

  const instanceUid = Math.random().toString(36).slice(2, 8);
  const subSelectId = `mpm-sub-${instanceUid}`;
  const permSelectId = `mpm-perm-${instanceUid}`;
  const permDescId = `mpm-perm-desc-${instanceUid}`;

  const selectedModelId = $derived((value ?? store.activeModel ?? 'neon').trim() || 'neon');
  const activeAgentId = $derived(store.activeAgentId);

  const subscriptions = $derived.by(() => {
    const enabled = store.agents.filter((a) => a.enabled);
    if (enabled.length > 0) return enabled;
    return [
      {
        id: 'agy',
        name: 'Antigravity ACP',
        description: 'Local Antigravity coding agent over ACP (`agy acp`).',
        transport: 'acp',
        command: 'agy',
        args: ['acp'],
        env: {},
        default_model: 'neon',
        enabled: true,
        builtin: true,
        available: true,
        resolved_command: null
      },
      {
        id: 'claude',
        name: 'Claude Code (ACP)',
        description: 'Claude Code via @agentclientprotocol/claude-agent-acp.',
        transport: 'acp',
        command: 'npx',
        args: ['-y', '@agentclientprotocol/claude-agent-acp'],
        env: {},
        default_model: 'sonnet',
        enabled: true,
        builtin: true,
        available: false,
        resolved_command: null
      }
    ];
  });

  const activeSubscription = $derived(
    subscriptions.find((a) => a.id === activeAgentId) ?? subscriptions[0] ?? null
  );

  const permissionModes = $derived(
    getPermissionModesForAgent(activeAgentId, store.providerModels, store.agents)
  );

  const activePermissionMode = $derived(
    resolveActivePermissionMode(activeAgentId, store.settings, store.providerModels, store.agents)
  );

  const families = $derived(
    buildModelFamiliesForAgent(activeAgentId, store.providerModels, store.agents)
  );

  const filteredFamilies = $derived.by(() => {
    const q = search.trim().toLowerCase();
    if (!q) return families;
    return families.filter(
      (f) =>
        f.label.toLowerCase().includes(q) ||
        f.fallbackModelId.toLowerCase().includes(q) ||
        f.supportedEfforts.some(
          (v) => v.modelId.toLowerCase().includes(q) || v.label.toLowerCase().includes(q)
        )
    );
  });

  const activeFamily = $derived(findFamilyForModel(selectedModelId, families) ?? families[0] ?? null);

  const activeFamilyLabel = $derived.by(() => {
    if (activeFamily) return activeFamily.label;
    return parseModelEffort(selectedModelId).baseName;
  });

  const supportedEfforts = $derived<EffortVariant[]>(activeFamily?.supportedEfforts ?? []);

  const activeEffortVariant = $derived<EffortVariant | null>(
    resolveEffortForModel(selectedModelId, activeFamily, store.effort)
  );

  const activeEffortIndex = $derived.by(() => {
    if (!activeEffortVariant || supportedEfforts.length === 0) return 0;
    const idx = supportedEfforts.findIndex((v) => v.id === activeEffortVariant.id);
    return idx >= 0 ? idx : 0;
  });

  const sliderFillWidth = $derived.by(() => {
    const n = supportedEfforts.length;
    if (n < 2) return '0px';
    if (activeEffortIndex <= 0) return '26px';
    if (activeEffortIndex >= n - 1) return 'calc(100% - 4px)';
    const ratio = activeEffortIndex / (n - 1);
    return `calc(14px + (100% - 32px) * ${ratio} + 12px)`;
  });

  $effect(() => {
    if (highlightedIndex >= filteredFamilies.length) {
      highlightedIndex = Math.max(0, filteredFamilies.length - 1);
    }
  });

  function selectModelId(modelId: string) {
    if (onChange) {
      onChange(modelId);
    } else {
      void store.setModel(modelId);
    }
  }

  function pickFamily(fam: ModelFamily) {
    const alreadySelected = activeFamily?.key === fam.key;
    const desired = activeEffortVariant?.id ?? store.effort;
    const resolved = resolveModelForEffort(fam, desired);
    selectModelId(resolved);
    search = '';

    // Keep popover open when switching to a model with effort levels so the user
    // immediately sees its supported efforts on the slider below; close otherwise.
    if (alreadySelected || fam.supportedEfforts.length < 2) {
      open = false;
    }
  }

  function pickEffortVariant(variant: EffortVariant) {
    store.setEffort(variant.id);
    if (variant.modelId !== selectedModelId) {
      selectModelId(variant.modelId);
    }
  }

  function handleEffortKeydown(e: KeyboardEvent) {
    if (supportedEfforts.length < 2) return;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
      e.preventDefault();
      const nextIdx = Math.min(supportedEfforts.length - 1, activeEffortIndex + 1);
      pickEffortVariant(supportedEfforts[nextIdx]);
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
      e.preventDefault();
      const prevIdx = Math.max(0, activeEffortIndex - 1);
      pickEffortVariant(supportedEfforts[prevIdx]);
    }
  }

  function handleSubscriptionChange(e: Event) {
    const nextAgentId = (e.currentTarget as HTMLSelectElement).value;
    void store.setAgent(nextAgentId);
  }

  function handlePermissionChange(e: Event) {
    const nextModeId = (e.currentTarget as HTMLSelectElement).value;
    void store.setPermissionMode(nextModeId, activeAgentId);
  }

  function toggleMenu(e: MouseEvent) {
    e.stopPropagation();
    open = !open;
    if (open) {
      updatePopoverPosition();
      window.dispatchEvent(
        new CustomEvent('clankers:close-popovers', { detail: 'model-picker' })
      );
      search = '';
      const activeIdx = families.findIndex((f) => f.key === activeFamily?.key);
      highlightedIndex = activeIdx >= 0 ? activeIdx : 0;
      requestAnimationFrame(() => {
        updatePopoverPosition();
        searchInputEl?.focus();
      });
    }
  }

  $effect(() => {
    if (!open || !triggerEl) return;
    updatePopoverPosition();
    const onViewportChange = () => updatePopoverPosition();
    window.addEventListener('resize', onViewportChange);
    window.addEventListener('scroll', onViewportChange, true);
    return () => {
      window.removeEventListener('resize', onViewportChange);
      window.removeEventListener('scroll', onViewportChange, true);
    };
  });

  function handleWindowClick() {
    if (open) open = false;
  }

  $effect(() => {
    const onClosePopovers = (e: Event) => {
      if ((e as CustomEvent).detail !== 'model-picker' && open) {
        open = false;
      }
    };
    window.addEventListener('clankers:close-popovers', onClosePopovers);
    return () => window.removeEventListener('clankers:close-popovers', onClosePopovers);
  });

  function handleMenuKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      open = false;
      requestAnimationFrame(() => triggerEl?.focus());
      return;
    }
    if (
      document.activeElement?.id === subSelectId ||
      document.activeElement?.id === permSelectId
    ) {
      return;
    }

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex = (highlightedIndex + 1) % filteredFamilies.length;
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex =
          (highlightedIndex - 1 + filteredFamilies.length) % filteredFamilies.length;
      }
    } else if (e.key === 'Enter' && document.activeElement === searchInputEl) {
      e.preventDefault();
      const fam = filteredFamilies[highlightedIndex];
      if (fam) {
        const desired = activeEffortVariant?.id ?? store.effort;
        selectModelId(resolveModelForEffort(fam, desired));
        open = false;
        search = '';
      }
    }
  }
</script>

<svelte:window onclick={handleWindowClick} />

<div class="mpm-anchor">
  <button
    bind:this={triggerEl}
    type="button"
    class="mpm-trigger"
    class:compact
    class:open
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label={activeEffortVariant
      ? `Model: ${activeFamilyLabel}, ${activeEffortVariant.label} effort, ${activeSubscription?.name ?? activeAgentId}, ${activePermissionMode.name} permissions`
      : `Model: ${activeFamilyLabel}, ${activeSubscription?.name ?? activeAgentId}, ${activePermissionMode.name} permissions`}
    title={activeEffortVariant
      ? `${activeFamilyLabel} (${activeEffortVariant.label}) · ${activeSubscription?.name ?? activeAgentId} · ${activePermissionMode.name}`
      : `${activeFamilyLabel} · ${activeSubscription?.name ?? activeAgentId} · ${activePermissionMode.name}`}
    onclick={toggleMenu}
  >
    <span class="mpm-name">{activeFamilyLabel}</span>
    {#if activeEffortVariant}
      <span class="mpm-effort">{activeEffortVariant.label}</span>
    {/if}
    {#if showPermissions && activePermissionMode.id !== 'default'}
      <span class="mpm-perm-pill" class:bypass={Boolean(activePermissionMode.isBypass)}>
        {#if activePermissionMode.isBypass}
          <Zap size={10} aria-hidden="true" />
        {/if}
        <span>{activePermissionMode.shortLabel ?? activePermissionMode.name}</span>
      </span>
    {/if}
    <ChevronDown size={13} class="mpm-caret" />
  </button>

  {#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={menuEl}
      class="mpm-popover"
      class:down={placement === 'down'}
      style={popoverStyle}
      role="dialog"
      aria-label="Model, effort, subscription, and permissions selector"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={handleMenuKeydown}
    >
      <div class="mpm-search-wrap">
        <input
          bind:this={searchInputEl}
          type="text"
          class="mpm-search"
          bind:value={search}
          placeholder="Search models..."
          aria-label="Search models"
          autocomplete="off"
          spellcheck="false"
        />
      </div>

      <div class="mpm-list" role="menu" aria-label="Models">
        {#if filteredFamilies.length === 0}
          <div class="mpm-empty">No matching models</div>
        {:else}
          {#each filteredFamilies as fam, idx (fam.key)}
            {@const isSelected = activeFamily?.key === fam.key}
            <button
              type="button"
              class="mpm-item"
              class:selected={isSelected}
              class:highlighted={idx === highlightedIndex && !isSelected}
              role="menuitemradio"
              aria-checked={isSelected}
              onmouseenter={() => (highlightedIndex = idx)}
              onclick={() => pickFamily(fam)}
            >
              <span class="mpm-item-left">
                <span class="mpm-item-label">{fam.label}</span>
                {#if fam.isDefault}
                  <span class="mpm-default-tag">Default</span>
                {/if}
              </span>
              {#if isSelected}
                <Check size={15} class="mpm-check" />
              {/if}
            </button>
          {/each}
        {/if}
      </div>

      {#if supportedEfforts.length >= 2 && activeEffortVariant}
        <div class="mpm-divider"></div>

        <div class="mpm-effort-section">
          <div class="mpm-effort-hdr">
            <span class="mpm-effort-model">{activeFamilyLabel}</span>
            <span class="mpm-effort-val">{activeEffortVariant.label}</span>
          </div>

          <div
            class="mpm-slider-track"
            role="radiogroup"
            aria-label={`Reasoning effort for ${activeFamilyLabel}`}
            tabindex="0"
            onkeydown={handleEffortKeydown}
          >
            <div class="mpm-slider-fill" style:width={sliderFillWidth}></div>
            <div class="mpm-slider-stops">
              {#each supportedEfforts as opt (opt.id)}
                {@const checked = opt.id === activeEffortVariant.id}
                <button
                  type="button"
                  class="mpm-stop"
                  class:active={checked}
                  role="radio"
                  aria-checked={checked}
                  aria-label={`${opt.label} effort`}
                  title={opt.label}
                  onclick={() => pickEffortVariant(opt)}
                >
                  <span class="mpm-dot" class:active={checked}></span>
                </button>
              {/each}
            </div>
          </div>
        </div>
      {/if}

      {#if showSubscription || (showPermissions && permissionModes.length > 0)}
        <div class="mpm-divider"></div>

        <div class="mpm-sub-section">
          {#if showSubscription}
            <div class="mpm-sub-row">
              <label for={subSelectId} class="mpm-sub-label">
                <span
                  class="mpm-sub-dot"
                  class:online={activeSubscription?.available ?? false}
                  aria-hidden="true"
                ></span>
                <span>Subscription</span>
              </label>
              <div class="mpm-sub-select-wrap">
                <select
                  id={subSelectId}
                  class="mpm-sub-select"
                  value={activeSubscription?.id ?? 'agy'}
                  aria-label="Subscription"
                  onchange={handleSubscriptionChange}
                >
                  {#each subscriptions as sub (sub.id)}
                    <option value={sub.id}>
                      {sub.name}{sub.available ? '' : ' (unavailable)'}
                    </option>
                  {/each}
                </select>
                <ChevronDown size={12} class="mpm-sub-caret" />
              </div>
            </div>
          {/if}

          {#if showPermissions && permissionModes.length > 0}
            <div class="mpm-perm-block">
              <div class="mpm-sub-row">
                <label for={permSelectId} class="mpm-sub-label">
                  {#if activePermissionMode.isBypass}
                    <Zap size={12} class="mpm-perm-ico bypass" aria-hidden="true" />
                  {:else}
                    <Shield size={12} class="mpm-perm-ico" aria-hidden="true" />
                  {/if}
                  <span>Permissions</span>
                </label>
                <div class="mpm-sub-select-wrap">
                  <select
                    id={permSelectId}
                    class="mpm-sub-select"
                    class:bypass={Boolean(activePermissionMode.isBypass)}
                    value={activePermissionMode.id}
                    aria-label="Permissions mode"
                    aria-describedby={activePermissionMode.description ? permDescId : undefined}
                    onchange={handlePermissionChange}
                  >
                    {#each permissionModes as mode (mode.id)}
                      <option value={mode.id}>{mode.name}</option>
                    {/each}
                  </select>
                  <ChevronDown size={12} class="mpm-sub-caret" />
                </div>
              </div>
              {#if activePermissionMode.description}
                <p id={permDescId} class="mpm-perm-desc">{activePermissionMode.description}</p>
              {/if}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .mpm-anchor {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .mpm-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid transparent;
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.12s ease, border-color 0.12s ease;
    max-width: 380px;
    white-space: nowrap;
  }

  .mpm-trigger.compact {
    height: 28px;
    padding: 0 9px;
    font-size: 12.5px;
  }

  .mpm-trigger:hover,
  .mpm-trigger.open {
    background: var(--bg-surface-hover);
    border-color: var(--border-subtle);
  }

  .mpm-name {
    color: var(--text-strong);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mpm-effort {
    color: var(--text-secondary);
    font-weight: 400;
    flex-shrink: 0;
  }

  .mpm-perm-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    line-height: 1.4;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .mpm-perm-pill.bypass {
    background: rgba(245, 158, 11, 0.14);
    border-color: rgba(245, 158, 11, 0.35);
    color: #f59e0b;
  }

  .mpm-trigger :global(.mpm-caret) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .mpm-popover {
    position: fixed;
    width: 296px;
    padding: 8px;
    border-radius: 16px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.5);
    z-index: 260;
    outline: none;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .mpm-search-wrap {
    padding: 2px 4px 6px;
  }

  .mpm-search {
    width: 100%;
    padding: 6px 8px;
    border: none;
    outline: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 14px;
    font-family: inherit;
    caret-color: var(--accent-color);
  }

  .mpm-search::placeholder {
    color: var(--text-secondary);
  }

  .mpm-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 230px;
    overflow-y: auto;
  }

  .mpm-empty {
    padding: 12px 10px;
    font-size: 13px;
    color: var(--text-muted);
    text-align: center;
  }

  .mpm-item {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 9px 11px;
    border-radius: 10px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 14px;
    font-weight: 450;
    text-align: left;
    cursor: pointer;
    transition: background 0.1s ease;
  }

  .mpm-item:hover,
  .mpm-item.highlighted {
    background: var(--bg-surface-hover);
  }

  .mpm-item.selected {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .mpm-item-left {
    display: inline-flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }

  .mpm-item-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-default-tag {
    font-size: 13px;
    color: var(--text-muted);
    font-weight: 400;
    flex-shrink: 0;
  }

  .mpm-item :global(.mpm-check) {
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .mpm-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 6px 2px;
  }

  .mpm-effort-section {
    padding: 4px 6px 6px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .mpm-effort-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 13px;
  }

  .mpm-effort-model {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-effort-val {
    color: var(--text-strong);
    font-weight: 500;
    flex-shrink: 0;
  }

  .mpm-slider-track {
    position: relative;
    height: 24px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    padding: 0 4px;
    outline: none;
  }

  .mpm-slider-track:focus-visible {
    border-color: var(--accent-border);
  }

  .mpm-slider-fill {
    position: absolute;
    top: 2px;
    bottom: 2px;
    left: 2px;
    max-width: calc(100% - 4px);
    border-radius: 999px;
    background: var(--bg-surface-active);
    transition: width 0.14s ease;
    pointer-events: none;
  }

  .mpm-slider-stops {
    position: relative;
    z-index: 1;
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .mpm-stop {
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    background: transparent;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    border-radius: 50%;
  }

  .mpm-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--text-muted);
    transition: transform 0.12s ease, background 0.12s ease, width 0.12s ease, height 0.12s ease;
  }

  .mpm-stop:hover .mpm-dot {
    background: var(--text-secondary);
  }

  .mpm-dot.active {
    width: 11px;
    height: 11px;
    background: var(--text-strong);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.35);
  }

  .mpm-sub-section {
    padding: 4px 6px 4px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .mpm-perm-block {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .mpm-sub-label :global(.mpm-perm-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .mpm-sub-label :global(.mpm-perm-ico.bypass) {
    color: #f59e0b;
  }

  .mpm-perm-desc {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--text-muted);
  }

  .mpm-sub-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .mpm-sub-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .mpm-sub-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .mpm-sub-dot.online {
    background: #22c55e;
  }

  .mpm-sub-select-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
    flex: 1;
    max-width: 175px;
  }

  .mpm-sub-select {
    width: 100%;
    appearance: none;
    -webkit-appearance: none;
    padding: 5px 24px 5px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-strong);
    font-size: 12.5px;
    font-weight: 500;
    font-family: inherit;
    cursor: pointer;
    outline: none;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mpm-sub-select.bypass {
    border-color: rgba(245, 158, 11, 0.4);
    color: #f59e0b;
  }

  .mpm-sub-select:hover,
  .mpm-sub-select:focus {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .mpm-sub-select-wrap :global(.mpm-sub-caret) {
    position: absolute;
    right: 8px;
    color: var(--text-secondary);
    pointer-events: none;
  }
</style>
