<script lang="ts">
  import { untrack } from 'svelte';
  import { ChevronDown, Check, Shield, Zap } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import {
    buildUnifiedModelFamilies,
    findFamilyForModel,
    getModelBrand,
    parseModelEffort,
    resolveEffortForModel,
    resolveModelForEffort,
    type EffortVariant,
    type ModelFamily
  } from '../models';
  import { getPermissionModesForAgent, resolveActivePermissionMode } from '../permissions';
  import { listenOutsideClick } from '../outsideClick';
  import { registerEscapeLayer } from '../escapeStack';
  import { computeFloatingPosition } from '../floating';

  interface Props {
    value?: string;
    onChange?: (modelId: string) => void;
    compact?: boolean;
    placement?: 'up' | 'down';
    showPermissions?: boolean;
  }

  let {
    value = undefined,
    onChange = undefined,
    compact = false,
    placement = 'up',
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

  const FALLBACK_HEIGHT = 420;

  function updatePopoverPosition() {
    if (!triggerEl || typeof window === 'undefined') return;
    const rect = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const width = Math.min(POPOVER_WIDTH, Math.max(220, vw - EDGE_PAD * 2));
    const offset = placement === 'down' ? 8 : 10;
    const pos = computeFloatingPosition(
      rect,
      { width, height: menuEl?.scrollHeight || FALLBACK_HEIGHT },
      { placement: placement === 'down' ? 'bottom' : 'top', align: 'end', offset, padding: EDGE_PAD }
    );
    // Anchor by `bottom` when above the trigger so filtering doesn't detach the popover from it.
    const vertical =
      pos.placement === 'top' ? `bottom: ${Math.round(vh - rect.top + offset)}px` : `top: ${pos.top}px`;
    popoverStyle = `left: ${pos.left}px; width: ${Math.round(width)}px; ${vertical}; max-height: ${Math.max(180, pos.maxHeight)}px`;
  }

  const instanceUid = Math.random().toString(36).slice(2, 8);
  const permSelectId = `mpm-perm-${instanceUid}`;
  const permDescId = `mpm-perm-desc-${instanceUid}`;
  const listboxId = `mpm-listbox-${instanceUid}`;
  const optionId = (key: string) => `mpm-opt-${instanceUid}-${key.replace(/[^a-zA-Z0-9_-]/g, '_')}`;

  const selectedModelId = $derived((value ?? store.activeModel ?? 'neon').trim() || 'neon');
  const activeAgentId = $derived(store.activeAgentId);
  /** Only the active-chat picker is affected by a running response; `onChange` pickers edit defaults. */
  const streamLocked = $derived(!onChange && store.isActiveChatStreaming);
  const STREAMING_NOTICE = 'Wait for the response to finish before switching models';

  const permissionModes = $derived(
    getPermissionModesForAgent(activeAgentId, store.providerModels, store.agents)
  );

  const activePermissionMode = $derived(
    resolveActivePermissionMode(activeAgentId, store.settings, store.providerModels, store.agents)
  );

  const families = $derived(
    buildUnifiedModelFamilies(store.providerModels, store.agents, store.integrations)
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

  const activeFamily = $derived(
    findFamilyForModel(selectedModelId, families, activeAgentId) ?? families[0] ?? null
  );

  const activeFamilyLabel = $derived.by(() => {
    if (activeFamily) return activeFamily.label;
    return parseModelEffort(selectedModelId).baseName;
  });

  const activeBrand = $derived(getModelBrand(activeFamilyLabel || selectedModelId));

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

  const famKey = (fam: ModelFamily) => `${fam.agentId ?? 'default'}:${fam.key}`;

  function agentLabel(agentId: string | undefined): string {
    if (!agentId) return 'Models';
    return store.agents.find((a) => a.id === agentId)?.name || agentId;
  }

  /** Families arrive contiguous per agent, so grouping keeps the flat index used for keyboard nav. */
  const familyGroups = $derived.by(() => {
    const groups: { agentId: string | undefined; label: string; items: { fam: ModelFamily; idx: number }[] }[] = [];
    filteredFamilies.forEach((fam, idx) => {
      const last = groups[groups.length - 1];
      if (last && last.agentId === fam.agentId) last.items.push({ fam, idx });
      else groups.push({ agentId: fam.agentId, label: agentLabel(fam.agentId), items: [{ fam, idx }] });
    });
    return groups;
  });
  const showGroupHeaders = $derived(new Set(families.map((f) => f.agentId)).size > 1);

  function switchesAgent(fam: ModelFamily): boolean {
    return Boolean(!onChange && store.activeChat && fam.agentId && fam.agentId !== activeAgentId);
  }

  $effect(() => {
    if (highlightedIndex >= filteredFamilies.length) {
      highlightedIndex = Math.max(0, filteredFamilies.length - 1);
    }
  });

  const highlightedFamily = $derived(filteredFamilies[highlightedIndex] ?? null);
  const activeDescendantId = $derived(
    highlightedFamily ? optionId(`${highlightedFamily.agentId ?? 'default'}-${highlightedFamily.key}`) : undefined
  );

  $effect(() => {
    if (!open || !activeDescendantId) return;
    document.getElementById(activeDescendantId)?.scrollIntoView({ block: 'nearest' });
  });

  function selectModelId(modelId: string, agentId?: string) {
    if (onChange) {
      onChange(modelId);
    } else {
      void store.setModel(modelId, agentId);
    }
  }

  function pickFamily(fam: ModelFamily) {
    if (streamLocked) return;
    const alreadySelected = activeFamily?.key === fam.key && activeFamily?.agentId === fam.agentId;
    const desired = activeEffortVariant?.id ?? store.effort;
    const resolved = resolveModelForEffort(fam, desired);
    selectModelId(resolved, fam.agentId);
    search = '';

    // Keep popover open when switching to a model with effort levels so the user
    // immediately sees its supported efforts on the slider below; close otherwise.
    if (alreadySelected || fam.supportedEfforts.length < 2) {
      open = false;
    }
  }

  function pickEffortVariant(variant: EffortVariant) {
    if (streamLocked) return;
    store.setEffort(variant.id);
    if (variant.modelId !== selectedModelId) {
      selectModelId(variant.modelId, activeFamily?.agentId);
    }
  }

  let effortStopEls = $state<HTMLButtonElement[]>([]);

  // Roving radiogroup: arrows/Home/End select and move DOM focus to the newly checked radio.
  function handleEffortKeydown(e: KeyboardEvent) {
    const n = supportedEfforts.length;
    if (streamLocked || n < 2) return;
    let nextIdx: number;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') nextIdx = Math.min(n - 1, activeEffortIndex + 1);
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') nextIdx = Math.max(0, activeEffortIndex - 1);
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = n - 1;
    else return;
    e.preventDefault();
    e.stopPropagation();
    pickEffortVariant(supportedEfforts[nextIdx]);
    effortStopEls[nextIdx]?.focus();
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

  $effect(() => {
    if (!open) return;
    return listenOutsideClick(
      () => [menuEl, triggerEl],
      () => {
        open = false;
      }
    );
  });

  $effect(() => {
    if (!open) return;
    return untrack(() =>
      registerEscapeLayer(`model-picker-${instanceUid}`, () => {
        open = false;
        requestAnimationFrame(() => triggerEl?.focus());
      })
    );
  });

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
    if (document.activeElement?.id === permSelectId) {
      return;
    }

    // Listbox navigation belongs to the combobox input only; the effort slider uses arrows too.
    if (document.activeElement !== searchInputEl) return;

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
    } else if ((e.key === 'Home' || e.key === 'End') && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex = e.key === 'Home' ? 0 : filteredFamilies.length - 1;
      }
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const fam = filteredFamilies[highlightedIndex];
      if (fam) pickFamily(fam);
    }
  }
</script>

<div class="mpm-anchor">
  <button
    bind:this={triggerEl}
    type="button"
    class="mpm-trigger"
    class:compact
    class:open
    aria-haspopup="dialog"
    aria-expanded={open}
    aria-label={activeEffortVariant
      ? `Model: ${activeFamilyLabel}, ${activeEffortVariant.label} effort, ${activePermissionMode.name} permissions`
      : `Model: ${activeFamilyLabel}, ${activePermissionMode.name} permissions`}
    title={activeEffortVariant
      ? `${activeFamilyLabel} (${activeEffortVariant.label}) · ${activePermissionMode.name}`
      : `${activeFamilyLabel} · ${activePermissionMode.name}`}
    onclick={toggleMenu}
  >
    <span
      class="mpm-name"
      class:brand-gemini={activeBrand === 'gemini'}
      class:brand-claude={activeBrand === 'claude'}
      class:brand-grok={activeBrand === 'grok'}
    >{activeFamilyLabel}</span>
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
      aria-label="Model, effort, and permissions selector"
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
          role="combobox"
          aria-expanded="true"
          aria-controls={listboxId}
          aria-autocomplete="list"
          aria-activedescendant={activeDescendantId}
          autocomplete="off"
          spellcheck="false"
        />
      </div>

      {#if streamLocked}
        <p class="mpm-notice" role="note">{STREAMING_NOTICE}</p>
      {/if}

      <div
        class="mpm-list"
        id={listboxId}
        role="listbox"
        aria-label="Models"
        aria-disabled={streamLocked || undefined}
      >
        {#if filteredFamilies.length === 0}
          <div class="mpm-empty" role="presentation">No matching models</div>
        {:else}
          {#each familyGroups as group (group.agentId ?? 'default')}
            <div
              class="mpm-group"
              role="group"
              aria-label={showGroupHeaders ? group.label : undefined}
            >
              {#if showGroupHeaders}
                <div class="mpm-group-hdr" aria-hidden="true">{group.label}</div>
              {/if}
              {#each group.items as { fam, idx } (famKey(fam))}
                {@const isSelected =
                  activeFamily?.key === fam.key && activeFamily?.agentId === fam.agentId}
                {@const famBrand = getModelBrand(fam.label || fam.fallbackModelId)}
                {@const crossAgent = switchesAgent(fam)}
                <!-- Options are not tab stops: focus stays in the combobox and aria-activedescendant
                     points here, per the WAI-ARIA combobox pattern. -->
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <div
                  id={optionId(`${fam.agentId ?? 'default'}-${fam.key}`)}
                  class="mpm-item"
                  class:selected={isSelected}
                  class:highlighted={idx === highlightedIndex}
                  class:locked={streamLocked}
                  role="option"
                  aria-selected={isSelected}
                  aria-disabled={streamLocked || undefined}
                  tabindex="-1"
                  title={streamLocked ? STREAMING_NOTICE : undefined}
                  onmouseenter={() => (highlightedIndex = idx)}
                  onmousedown={(e) => e.preventDefault()}
                  onclick={() => pickFamily(fam)}
                >
                  <span class="mpm-item-left">
                    <span
                      class="mpm-item-label"
                      class:brand-gemini={famBrand === 'gemini'}
                      class:brand-claude={famBrand === 'claude'}
                      class:brand-grok={famBrand === 'grok'}
                    >{fam.label}</span>
                    {#if fam.isDefault}
                      <span class="mpm-default-tag">Default</span>
                    {/if}
                  </span>
                  {#if isSelected}
                    <Check size={15} class="mpm-check" aria-hidden="true" />
                  {:else if crossAgent}
                    <span class="mpm-switch-badge">Switches agent · new session</span>
                  {/if}
                </div>
              {/each}
            </div>
          {/each}
        {/if}
      </div>

      {#if supportedEfforts.length >= 2 && activeEffortVariant}
        <div class="mpm-divider"></div>

        <div class="mpm-effort-section">
          <div class="mpm-effort-hdr">
            <span
              class="mpm-effort-model"
              class:brand-gemini={activeBrand === 'gemini'}
              class:brand-claude={activeBrand === 'claude'}
              class:brand-grok={activeBrand === 'grok'}
            >{activeFamilyLabel}</span>
            <span class="mpm-effort-val">{activeEffortVariant.label}</span>
          </div>

          <div
            class="mpm-slider-track"
            role="radiogroup"
            aria-label={`Reasoning effort for ${activeFamilyLabel}`}
            aria-disabled={streamLocked || undefined}
            tabindex="-1"
            onkeydown={handleEffortKeydown}
          >
            <div class="mpm-slider-fill" style:width={sliderFillWidth}></div>
            <div class="mpm-slider-stops">
              {#each supportedEfforts as opt, idx (opt.id)}
                {@const checked = opt.id === activeEffortVariant.id}
                <button
                  type="button"
                  class="mpm-stop"
                  class:active={checked}
                  role="radio"
                  aria-checked={checked}
                  aria-label={`${opt.label} effort`}
                  tabindex={idx === activeEffortIndex ? 0 : -1}
                  aria-disabled={streamLocked || undefined}
                  title={streamLocked ? STREAMING_NOTICE : opt.label}
                  bind:this={effortStopEls[idx]}
                  onclick={() => pickEffortVariant(opt)}
                >
                  <span class="mpm-dot" class:active={checked}></span>
                </button>
              {/each}
            </div>
          </div>
        </div>
      {/if}

      {#if showPermissions && permissionModes.length > 0}
        <div class="mpm-divider"></div>

        <div class="mpm-sub-section">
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

  .mpm-name.brand-claude,
  .mpm-item-label.brand-claude,
  .mpm-effort-model.brand-claude {
    color: var(--brand-claude-text);
  }

  .mpm-name.brand-gemini,
  .mpm-item-label.brand-gemini,
  .mpm-effort-model.brand-gemini {
    color: var(--brand-gemini-text);
    background: var(--brand-gemini-gradient);
    -webkit-background-clip: text;
    background-clip: text;
    -webkit-text-fill-color: transparent;
  }

  .mpm-name.brand-grok,
  .mpm-item-label.brand-grok,
  .mpm-effort-model.brand-grok {
    color: var(--brand-grok-text);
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
    background: var(--warning-soft);
    border-color: var(--warning-border);
    color: var(--warning);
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
    box-shadow: var(--shadow-pop);
    z-index: var(--z-popover);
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
    border-radius: 8px;
  }

  .mpm-search:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 0;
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
    transition: background 0.1s ease, box-shadow 0.1s ease;
    user-select: none;
  }

  .mpm-item:hover {
    background: var(--bg-surface-hover);
  }

  .mpm-item.selected {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  /* Highlight is a ring, independent of the ✓ selection, so it stays visible on the selected row. */
  .mpm-item.highlighted {
    box-shadow: inset 0 0 0 1.5px var(--focus-ring);
  }

  .mpm-item.highlighted:not(.selected) {
    background: var(--bg-surface-hover);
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

  /* Focus sits on the checked radio (roving tabindex); ring the whole track like a slider. */
  .mpm-slider-track:has(.mpm-stop:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .mpm-stop:focus-visible {
    outline: none;
  }

  .mpm-slider-track[aria-disabled='true'] {
    opacity: 0.55;
  }

  .mpm-group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .mpm-group + .mpm-group {
    margin-top: 4px;
  }

  .mpm-group-hdr {
    padding: 6px 11px 2px;
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .mpm-switch-badge {
    flex-shrink: 0;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: var(--text-2xs);
    font-weight: 500;
    white-space: nowrap;
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    color: var(--warning);
  }

  .mpm-item.locked {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .mpm-notice {
    margin: 0 4px 4px;
    padding: 6px 8px;
    border-radius: 8px;
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    color: var(--text-primary);
    font-size: 12px;
    line-height: 1.35;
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
    color: var(--warning);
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
    border-color: var(--warning-border);
    color: var(--warning);
  }

  .mpm-sub-select:hover,
  .mpm-sub-select:focus {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .mpm-sub-select:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .mpm-sub-select-wrap :global(.mpm-sub-caret) {
    position: absolute;
    right: 8px;
    color: var(--text-secondary);
    pointer-events: none;
  }
</style>
