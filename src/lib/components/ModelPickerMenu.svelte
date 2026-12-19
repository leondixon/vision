<script lang="ts">
  import { untrack } from 'svelte';
  import { ChevronDown, ChevronRight, Check, Layers, Shield, Zap } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import { shortcutsStore } from '../stores/shortcuts.svelte';
  import { findShortcutForModelFamily, formatAccelerator } from '../shortcuts';
  import { isMac } from './shell/platform';
  import {
    buildUnifiedModelFamilies,
    findFamilyForModel,
    isOrchestratorCapableFamily,
    parseModelEffort,
    resolveEffortForModel,
    resolveModelForEffort,
    type EffortLevel,
    type EffortVariant,
    type ModelFamily
  } from '../models';
  import { shortModelName } from '../teamDisplay';
  import { getPermissionModesForAgent, resolveActivePermissionMode } from '../permissions';
  import { registerEscapeLayer } from '../escapeStack';
  import Popover from './ui/Popover.svelte';
  import SearchInput from './ui/SearchInput.svelte';
  import Badge from './ui/Badge.svelte';
  import Kbd from './ui/Kbd.svelte';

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
  let highlightedIndex = $state(-1);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let listboxEl = $state<HTMLDivElement | null>(null);
  let permRowEl = $state<HTMLButtonElement | null>(null);
  let permSubEl = $state<HTMLDivElement | null>(null);
  let permissionsExpanded = $state(false);
  let orchestrationExpanded = $state(false);
  let effortStopEls = $state<HTMLButtonElement[]>([]);
  let orchMainEffortStopEls = $state<HTMLButtonElement[]>([]);
  let orchSubEffortStopEls = $state<HTMLButtonElement[]>([]);

  // Claude-style: short lists stay clean; search only earns its space once the list is long.
  const SEARCH_THRESHOLD = 8;
  const SHORTCUT_COUNT = 4;
  const POPOVER_WIDTH = 'min(296px, calc(100vw - 20px))';
  const POPOVER_WIDE_WIDTH = 'min(584px, calc(100vw - 20px))';

  const instanceUid = Math.random().toString(36).slice(2, 8);
  const pickerKey = `model-picker-${instanceUid}`;
  const permSubId = `mpm-perm-sub-${instanceUid}`;
  const listboxId = `mpm-listbox-${instanceUid}`;
  const optionId = (key: string) => `mpm-opt-${instanceUid}-${key.replace(/[^a-zA-Z0-9_-]/g, '_')}`;

  const selectedModelId = $derived((value ?? store.activeModel ?? 'neon').trim() || 'neon');
  const activeAgentId = $derived(store.activeAgentId);
  const isOrchestrationActive = $derived(!onChange && activeAgentId === 'orchestration');
  const effectivePermissionAgentId = $derived(
    isOrchestrationActive ? store.settings.orchestration_main_agent || 'agy' : activeAgentId
  );
  /** Only the active-chat picker is affected by a running response; `onChange` pickers edit defaults. */
  const streamLocked = $derived(!onChange && store.isActiveChatStreaming);
  const STREAMING_NOTICE = 'Wait for the response to finish before switching models';

  const permissionModes = $derived(
    getPermissionModesForAgent(effectivePermissionAgentId, store.providerModels, store.agents)
  );

  const activePermissionMode = $derived(
    resolveActivePermissionMode(
      effectivePermissionAgentId,
      store.settings,
      store.providerModels,
      store.agents
    )
  );

  const families = $derived(
    buildUnifiedModelFamilies(store.providerModels, store.agents, store.integrations)
  );

  const orchestratorMainFamilies = $derived(families.filter(isOrchestratorCapableFamily));
  const orchMainAgent = $derived(store.settings.orchestration_main_agent || 'agy');
  const orchMainModel = $derived(store.settings.orchestration_main_model || 'gemini-4-neon-high');
  const orchSubAgent = $derived(store.settings.orchestration_sub_agent || 'agy');
  const orchSubModel = $derived(store.settings.orchestration_sub_model || 'gemini-4-helium-xhigh');

  const orchMainFamily = $derived(
    findFamilyForModel(orchMainModel, orchestratorMainFamilies, orchMainAgent) ??
      orchestratorMainFamilies[0] ??
      null
  );
  const orchMainEffort = $derived(
    resolveEffortForModel(orchMainModel, orchMainFamily, 'high')
  );
  const orchSubFamily = $derived(
    findFamilyForModel(orchSubModel, families, orchSubAgent) ?? families[0] ?? null
  );
  const orchSubEffort = $derived(
    resolveEffortForModel(orchSubModel, orchSubFamily, 'xhigh')
  );

  const orchShortPair = $derived.by(() => {
    const mainName = shortModelName(orchMainFamily?.label || orchMainModel);
    const subName = shortModelName(orchSubFamily?.label || orchSubModel);
    return `${mainName} → ${subName}`;
  });

  const popoverWidth = $derived(
    !onChange && orchestrationExpanded ? POPOVER_WIDE_WIDTH : POPOVER_WIDTH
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

  const showSearch = $derived(families.length > SEARCH_THRESHOLD);
  const showShortcuts = $derived(!showSearch);

  const supportedEfforts = $derived<EffortVariant[]>(activeFamily?.supportedEfforts ?? []);

  const activeEffortVariant = $derived<EffortVariant | null>(
    resolveEffortForModel(selectedModelId, activeFamily, store.effort)
  );

  const activeEffortIndex = $derived.by(() => {
    if (!activeEffortVariant || supportedEfforts.length === 0) return 0;
    const idx = supportedEfforts.findIndex((v) => v.id === activeEffortVariant.id);
    return idx >= 0 ? idx : 0;
  });

  function computeSliderFillWidth(count: number, activeIdx: number): string {
    if (count < 2) return '0px';
    if (activeIdx <= 0) return '26px';
    if (activeIdx >= count - 1) return 'calc(100% - 4px)';
    const ratio = activeIdx / (count - 1);
    return `calc(14px + (100% - 32px) * ${ratio} + 12px)`;
  }

  const sliderFillWidth = $derived(
    computeSliderFillWidth(supportedEfforts.length, activeEffortIndex)
  );

  const orchMainEfforts = $derived<EffortVariant[]>(orchMainFamily?.supportedEfforts ?? []);
  const orchMainEffortIndex = $derived.by(() => {
    if (!orchMainEffort || orchMainEfforts.length === 0) return 0;
    const idx = orchMainEfforts.findIndex((v) => v.id === orchMainEffort.id);
    return idx >= 0 ? idx : 0;
  });
  const orchMainSliderFillWidth = $derived(
    computeSliderFillWidth(orchMainEfforts.length, orchMainEffortIndex)
  );

  const orchSubEfforts = $derived<EffortVariant[]>(orchSubFamily?.supportedEfforts ?? []);
  const orchSubEffortIndex = $derived.by(() => {
    if (!orchSubEffort || orchSubEfforts.length === 0) return 0;
    const idx = orchSubEfforts.findIndex((v) => v.id === orchSubEffort.id);
    return idx >= 0 ? idx : 0;
  });
  const orchSubSliderFillWidth = $derived(
    computeSliderFillWidth(orchSubEfforts.length, orchSubEffortIndex)
  );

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

  $effect(() => {
    if (filteredFamilies.length === 0) {
      highlightedIndex = -1;
    } else if (highlightedIndex >= filteredFamilies.length) {
      highlightedIndex = filteredFamilies.length - 1;
    }
  });

  const highlightedFamily = $derived(
    highlightedIndex >= 0 ? (filteredFamilies[highlightedIndex] ?? null) : null
  );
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
    orchestrationExpanded = false;
    const alreadySelected =
      !isOrchestrationActive && activeFamily?.key === fam.key && activeFamily?.agentId === fam.agentId;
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

  function selectOrchestrationMode() {
    if (streamLocked) return;
    highlightedIndex = -1;
    if (!isOrchestrationActive) {
      selectModelId(orchMainModel, 'orchestration');
      orchestrationExpanded = true;
    } else {
      orchestrationExpanded = !orchestrationExpanded;
    }
  }

  function setOrchMainFamily(fam: ModelFamily) {
    const desired: EffortLevel = orchMainEffort?.id ?? 'high';
    const resolved = resolveModelForEffort(fam, desired);
    const nextAgent = fam.agentId || 'agy';
    void store.patchSettings({
      orchestration_main_agent: nextAgent,
      orchestration_main_model: resolved
    });
    if (isOrchestrationActive) {
      selectModelId(resolved, 'orchestration');
    }
  }

  function setOrchMainEffort(variant: EffortVariant) {
    const nextAgent = orchMainFamily?.agentId || orchMainAgent;
    void store.patchSettings({
      orchestration_main_agent: nextAgent,
      orchestration_main_model: variant.modelId
    });
    if (isOrchestrationActive) {
      selectModelId(variant.modelId, 'orchestration');
    }
  }

  function setOrchSubFamily(fam: ModelFamily) {
    const desired: EffortLevel = orchSubEffort?.id ?? 'xhigh';
    const resolved = resolveModelForEffort(fam, desired);
    const nextAgent = fam.agentId || 'agy';
    void store.patchSettings({
      orchestration_sub_agent: nextAgent,
      orchestration_sub_model: resolved
    });
  }

  function setOrchSubEffort(variant: EffortVariant) {
    const nextAgent = orchSubFamily?.agentId || orchSubAgent;
    void store.patchSettings({
      orchestration_sub_agent: nextAgent,
      orchestration_sub_model: variant.modelId
    });
  }

  function pickEffortVariant(variant: EffortVariant) {
    if (streamLocked) return;
    store.setEffort(variant.id);
    if (variant.modelId !== selectedModelId) {
      selectModelId(variant.modelId, activeFamily?.agentId);
    }
  }

  // Roving radiogroup: arrows/Home/End select and move DOM focus to the newly checked radio.
  function handleSliderKeydown(
    e: KeyboardEvent,
    variants: EffortVariant[],
    activeIdx: number,
    onPick: (variant: EffortVariant) => void,
    stopEls: HTMLButtonElement[],
    disabled = false
  ) {
    const n = variants.length;
    if (disabled || n < 2) return;
    let nextIdx: number;
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') nextIdx = Math.min(n - 1, activeIdx + 1);
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') nextIdx = Math.max(0, activeIdx - 1);
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = n - 1;
    else return;
    e.preventDefault();
    e.stopPropagation();
    onPick(variants[nextIdx]);
    stopEls[nextIdx]?.focus();
  }

  function pickPermissionMode(modeId: string) {
    void store.setPermissionMode(modeId, effectivePermissionAgentId);
    collapsePermissions(true);
  }

  function permSubItems(): HTMLButtonElement[] {
    return Array.from(permSubEl?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]') ?? []);
  }

  function expandPermissions(focusItem: boolean) {
    permissionsExpanded = true;
    if (!focusItem) return;
    requestAnimationFrame(() => {
      const items = permSubItems();
      (items.find((el) => el.getAttribute('aria-checked') === 'true') ?? items[0])?.focus();
    });
  }

  function collapsePermissions(restoreFocus: boolean) {
    const wasExpanded = permissionsExpanded;
    permissionsExpanded = false;
    if (restoreFocus && wasExpanded) requestAnimationFrame(() => permRowEl?.focus());
  }

  function togglePermissions(e: MouseEvent) {
    if (permissionsExpanded) collapsePermissions(false);
    // detail === 0 means keyboard activation (Enter/Space): move focus into the submenu.
    else expandPermissions(e.detail === 0);
  }

  function handlePermRowKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowRight' || (e.key === 'ArrowDown' && permissionsExpanded)) {
      e.preventDefault();
      expandPermissions(true);
    } else if (e.key === 'ArrowLeft' && permissionsExpanded) {
      e.preventDefault();
      collapsePermissions(true);
    }
  }

  function handlePermSubmenuKeydown(e: KeyboardEvent) {
    const items = permSubItems();
    if (items.length === 0) return;
    const idx = items.indexOf(document.activeElement as HTMLButtonElement);
    let next: number | null = null;
    if (e.key === 'ArrowDown') next = idx < 0 ? 0 : (idx + 1) % items.length;
    else if (e.key === 'ArrowUp') next = idx <= 0 ? items.length - 1 : idx - 1;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = items.length - 1;
    else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      collapsePermissions(true);
      return;
    }
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation();
    items[next]?.focus();
  }

  function closeMenu(restoreFocus = false) {
    open = false;
    highlightedIndex = -1;
    if (restoreFocus) requestAnimationFrame(() => triggerEl?.focus());
  }

  function toggleMenu(e: MouseEvent) {
    open = !open;
    if (open) {
      search = '';
      permissionsExpanded = false;
      orchestrationExpanded = isOrchestrationActive;
      if (e.detail === 0 && !isOrchestrationActive) {
        const activeIdx = families.findIndex(
          (f) => f.key === activeFamily?.key && f.agentId === activeFamily?.agentId
        );
        highlightedIndex = activeIdx >= 0 ? activeIdx : -1;
      } else {
        highlightedIndex = -1;
      }
      requestAnimationFrame(() => (searchInputEl ?? listboxEl)?.focus());
    }
  }

  $effect(() => {
    if (!open || !permissionsExpanded) return;
    return untrack(() =>
      registerEscapeLayer(`model-picker-sub-${instanceUid}`, () => collapsePermissions(true))
    );
  });

  function handleMenuKeydown(e: KeyboardEvent) {
    // Listbox navigation belongs to the search combobox (or the listbox itself when search is hidden).
    const focused = document.activeElement;
    if (focused !== searchInputEl && focused !== listboxEl) return;

    if (showShortcuts && focused === listboxEl && /^[1-9]$/.test(e.key) && !e.metaKey && !e.ctrlKey && !e.altKey) {
      const n = Number(e.key);
      const fam = n <= SHORTCUT_COUNT ? filteredFamilies[n - 1] : undefined;
      if (fam) {
        e.preventDefault();
        highlightedIndex = n - 1;
        pickFamily(fam);
      }
      return;
    }

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex =
          highlightedIndex < 0 ? 0 : (highlightedIndex + 1) % filteredFamilies.length;
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex =
          highlightedIndex < 0
            ? filteredFamilies.length - 1
            : (highlightedIndex - 1 + filteredFamilies.length) % filteredFamilies.length;
      }
    } else if (
      (e.key === 'Home' || e.key === 'End') &&
      (focused === listboxEl || e.ctrlKey || e.metaKey)
    ) {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex = e.key === 'Home' ? 0 : filteredFamilies.length - 1;
      }
    } else if (e.key === 'Enter' || (e.key === ' ' && focused === listboxEl)) {
      e.preventDefault();
      const fam = highlightedIndex >= 0 ? filteredFamilies[highlightedIndex] : undefined;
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
    aria-label={isOrchestrationActive
      ? `Orchestration: ${orchShortPair}, ${activePermissionMode.name} permissions`
      : activeEffortVariant
        ? `Model: ${activeFamilyLabel}, ${activeEffortVariant.label} effort, ${activePermissionMode.name} permissions`
        : `Model: ${activeFamilyLabel}, ${activePermissionMode.name} permissions`}
    title={isOrchestrationActive
      ? `Orchestration (${orchShortPair}) · ${activePermissionMode.name}`
      : activeEffortVariant
        ? `${activeFamilyLabel} (${activeEffortVariant.label}) · ${activePermissionMode.name}`
        : `${activeFamilyLabel} · ${activePermissionMode.name}`}
    onclick={toggleMenu}
  >
    {#if isOrchestrationActive}
      <Layers size={12} class="mpm-orch-ico" aria-hidden="true" />
      <span class="mpm-name">Orchestration</span>
      <span class="mpm-effort">{orchShortPair}</span>
    {:else}
      <span class="mpm-name">{activeFamilyLabel}</span>
      {#if activeEffortVariant}
        <span class="mpm-effort">{activeEffortVariant.label}</span>
      {/if}
    {/if}
    {#if showPermissions && activePermissionMode.id !== 'default'}
      <Badge
        size="xs"
        pill
        tone={activePermissionMode.isBypass ? 'warning' : 'neutral'}
        class="mpm-perm-badge"
      >
        {#if activePermissionMode.isBypass}
          <Zap size={10} aria-hidden="true" />
        {:else}
          <Shield size={10} class="mpm-perm-shield" aria-hidden="true" />
        {/if}
        <span class="mpm-perm-label">{activePermissionMode.shortLabel ?? activePermissionMode.name}</span>
      </Badge>
    {/if}
    <ChevronDown size={13} class="mpm-caret" aria-hidden="true" />
  </button>

  <Popover
    {open}
    anchorEl={triggerEl}
    onClose={closeMenu}
    popoverKey={pickerKey}
    placement={placement === 'down' ? 'bottom' : 'top'}
    align="end"
    offset={placement === 'down' ? 8 : 10}
    ariaLabel="Model, effort, and permissions selector"
    minWidth={popoverWidth}
    maxWidth={popoverWidth}
    onkeydown={handleMenuKeydown}
  >
    <div class="mpm-layout" class:wide={!onChange && orchestrationExpanded}>
    <div class="mpm-body">
      {#if showSearch}
        <div class="mpm-search-wrap">
          <SearchInput
            bind:value={search}
            bind:inputEl={searchInputEl}
            size="sm"
            placeholder="Search models..."
            ariaLabel="Search models"
            role="combobox"
            aria-expanded="true"
            aria-controls={listboxId}
            aria-autocomplete="list"
            aria-activedescendant={activeDescendantId}
          />
        </div>
      {/if}

      {#if streamLocked}
        <p class="mpm-notice" role="note">{STREAMING_NOTICE}</p>
      {/if}

      <!-- Without search the listbox itself takes focus and tracks the highlighted option. -->
      <div
        bind:this={listboxEl}
        class="mpm-list"
        id={listboxId}
        role="listbox"
        aria-label={showShortcuts ? 'Models (press 1–4 to pick)' : 'Models'}
        aria-disabled={streamLocked || undefined}
        aria-activedescendant={showSearch ? undefined : activeDescendantId}
        tabindex={showSearch ? undefined : 0}
        onmouseleave={() => (highlightedIndex = -1)}
        onblur={() => (highlightedIndex = -1)}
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
                  !isOrchestrationActive &&
                  activeFamily?.key === fam.key &&
                  activeFamily?.agentId === fam.agentId}
                {@const chatShortcut = !onChange
                  ? findShortcutForModelFamily(fam, families, shortcutsStore.bindings)
                  : null}
                <!-- Options are not tab stops: focus stays on the combobox/listbox and
                     aria-activedescendant points here, per the WAI-ARIA pattern. -->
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
                  aria-keyshortcuts={chatShortcut
                    ? formatAccelerator(chatShortcut.keys, isMac)
                    : showShortcuts && idx < SHORTCUT_COUNT
                      ? String(idx + 1)
                      : undefined}
                  tabindex="-1"
                  title={streamLocked ? STREAMING_NOTICE : undefined}
                  onmouseenter={() => (highlightedIndex = idx)}
                  onmouseleave={() => {
                    if (highlightedIndex === idx) highlightedIndex = -1;
                  }}
                  onmousedown={(e) => e.preventDefault()}
                  onclick={() => pickFamily(fam)}
                >
                  <span class="mpm-check-slot" aria-hidden="true">
                    {#if isSelected}
                      <Check size={14} class="mpm-check" />
                    {/if}
                  </span>
                  <span class="mpm-item-left">
                    <span class="mpm-item-label">{fam.label}</span>
                    {#if fam.isDefault}
                      <span class="mpm-default-tag">Default</span>
                    {/if}
                  </span>
                  {#if chatShortcut}
                    <Kbd aria-hidden="true">{formatAccelerator(chatShortcut.keys, isMac)}</Kbd>
                  {:else if onChange && showShortcuts && idx < SHORTCUT_COUNT}
                    <Kbd aria-hidden="true">{idx + 1}</Kbd>
                  {/if}
                </div>
              {/each}
            </div>
          {/each}
        {/if}
      </div>

      {#if !onChange}
        <div class="mpm-divider" role="separator"></div>

        <button
          type="button"
          class="mpm-row mpm-orch-row"
          class:selected={isOrchestrationActive}
          class:expanded={orchestrationExpanded}
          aria-expanded={orchestrationExpanded}
          aria-disabled={streamLocked || undefined}
          title={streamLocked ? STREAMING_NOTICE : `Orchestration (${orchShortPair})`}
          onclick={selectOrchestrationMode}
        >
          <span class="mpm-check-slot" aria-hidden="true">
            {#if isOrchestrationActive}
              <Check size={14} class="mpm-check" />
            {:else}
              <Layers size={13} class="mpm-row-ico" />
            {/if}
          </span>
          <span class="mpm-row-label">Orchestration</span>
          <span class="mpm-row-value">{orchShortPair}</span>
          <ChevronRight size={13} class="mpm-orch-caret" aria-hidden="true" />
        </button>
      {/if}

      {#if !isOrchestrationActive && supportedEfforts.length >= 2 && activeEffortVariant}
        <div class="mpm-divider" role="separator"></div>

        <div class="mpm-effort-section">
          <div class="mpm-effort-hdr">
            <span class="mpm-effort-model">{activeFamilyLabel}</span>
            <span class="mpm-effort-val">{activeEffortVariant.label}</span>
          </div>

          <div
            class="mpm-slider-track"
            role="radiogroup"
            aria-label={`Reasoning effort for ${activeFamilyLabel}`}
            aria-disabled={streamLocked || undefined}
            tabindex="-1"
            onkeydown={(e) =>
              handleSliderKeydown(
                e,
                supportedEfforts,
                activeEffortIndex,
                pickEffortVariant,
                effortStopEls,
                streamLocked
              )}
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
        <div class="mpm-divider" role="separator"></div>

        <button
          bind:this={permRowEl}
          type="button"
          class="mpm-row"
          class:expanded={permissionsExpanded}
          aria-haspopup="menu"
          aria-expanded={permissionsExpanded}
          aria-controls={permSubId}
          aria-label={`Permissions: ${activePermissionMode.name}`}
          onclick={togglePermissions}
          onkeydown={handlePermRowKeydown}
        >
          {#if activePermissionMode.isBypass}
            <Zap size={13} class="mpm-row-ico bypass" aria-hidden="true" />
          {:else}
            <Shield size={13} class="mpm-row-ico" aria-hidden="true" />
          {/if}
          <span class="mpm-row-label">Permissions</span>
          <span class="mpm-row-value" class:bypass={Boolean(activePermissionMode.isBypass)}>
            {activePermissionMode.shortLabel ?? activePermissionMode.name}
          </span>
          <ChevronRight size={13} class="mpm-row-caret" aria-hidden="true" />
        </button>

        {#if permissionsExpanded}
          <div
            bind:this={permSubEl}
            id={permSubId}
            class="mpm-sub"
            role="menu"
            aria-label="Permissions mode"
            tabindex="-1"
            onkeydown={handlePermSubmenuKeydown}
          >
            {#each permissionModes as mode (mode.id)}
              {@const checked = mode.id === activePermissionMode.id}
              {@const descId = `mpm-perm-desc-${instanceUid}-${mode.id.replace(/[^a-zA-Z0-9_-]/g, '_')}`}
              <button
                type="button"
                class="mpm-sub-item"
                class:bypass={Boolean(mode.isBypass)}
                role="menuitemradio"
                aria-checked={checked}
                aria-describedby={mode.description ? descId : undefined}
                tabindex="-1"
                onclick={() => pickPermissionMode(mode.id)}
              >
                <span class="mpm-check-slot" aria-hidden="true">
                  {#if checked}<Check size={13} class="mpm-check" />{/if}
                </span>
                <span class="mpm-sub-text">
                  <span class="mpm-sub-name">{mode.name}</span>
                  {#if mode.description}
                    <span id={descId} class="mpm-sub-desc">{mode.description}</span>
                  {/if}
                </span>
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    {#if !onChange && orchestrationExpanded}
      <div class="mpm-orch-pane" role="region" aria-label="Orchestration agents">
        <div class="mpm-orch-section">
          <div class="mpm-orch-hdr">
            <span class="mpm-orch-title">Orchestrator</span>
            {#if orchMainEffort && orchMainEfforts.length < 2}
              <span class="mpm-orch-badge">{orchMainEffort.label}</span>
            {/if}
          </div>
          <div class="mpm-orch-list" role="radiogroup" aria-label="Orchestrator model">
            {#each orchestratorMainFamilies as fam (famKey(fam))}
              {@const checked =
                orchMainFamily?.key === fam.key && orchMainFamily?.agentId === fam.agentId}
              <button
                type="button"
                class="mpm-orch-opt"
                class:active={checked}
                role="radio"
                aria-checked={checked}
                onclick={() => setOrchMainFamily(fam)}
              >
                <span class="mpm-check-slot" aria-hidden="true">
                  {#if checked}<Check size={12} class="mpm-check" />{/if}
                </span>
                <span class="mpm-orch-opt-label">{fam.label}</span>
              </button>
            {/each}
          </div>
          {#if orchMainEfforts.length >= 2 && orchMainEffort}
            <div class="mpm-orch-effort">
              <div class="mpm-orch-effort-hdr">
                <span class="mpm-orch-effort-label">Effort</span>
                <span class="mpm-effort-val">{orchMainEffort.label}</span>
              </div>
              <div
                class="mpm-slider-track"
                role="radiogroup"
                aria-label="Orchestrator effort"
                tabindex="-1"
                onkeydown={(e) =>
                  handleSliderKeydown(
                    e,
                    orchMainEfforts,
                    orchMainEffortIndex,
                    setOrchMainEffort,
                    orchMainEffortStopEls
                  )}
              >
                <div class="mpm-slider-fill" style:width={orchMainSliderFillWidth}></div>
                <div class="mpm-slider-stops">
                  {#each orchMainEfforts as opt, idx (opt.id)}
                    {@const checked = opt.id === orchMainEffort.id}
                    <button
                      type="button"
                      class="mpm-stop"
                      class:active={checked}
                      role="radio"
                      aria-checked={checked}
                      aria-label={`Orchestrator ${opt.label} effort`}
                      tabindex={idx === orchMainEffortIndex ? 0 : -1}
                      title={opt.label}
                      bind:this={orchMainEffortStopEls[idx]}
                      onclick={() => setOrchMainEffort(opt)}
                    >
                      <span class="mpm-dot" class:active={checked}></span>
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          {/if}
        </div>

        <div class="mpm-divider" role="separator"></div>

        <div class="mpm-orch-section">
          <div class="mpm-orch-hdr">
            <span class="mpm-orch-title">Sub-agent</span>
            {#if orchSubEffort && orchSubEfforts.length < 2}
              <span class="mpm-orch-badge">{orchSubEffort.label}</span>
            {/if}
          </div>
          <div class="mpm-orch-list" role="radiogroup" aria-label="Sub-agent model">
            {#each families as fam (famKey(fam))}
              {@const checked =
                orchSubFamily?.key === fam.key && orchSubFamily?.agentId === fam.agentId}
              <button
                type="button"
                class="mpm-orch-opt"
                class:active={checked}
                role="radio"
                aria-checked={checked}
                onclick={() => setOrchSubFamily(fam)}
              >
                <span class="mpm-check-slot" aria-hidden="true">
                  {#if checked}<Check size={12} class="mpm-check" />{/if}
                </span>
                <span class="mpm-orch-opt-label">{fam.label}</span>
              </button>
            {/each}
          </div>
          {#if orchSubEfforts.length >= 2 && orchSubEffort}
            <div class="mpm-orch-effort">
              <div class="mpm-orch-effort-hdr">
                <span class="mpm-orch-effort-label">Effort</span>
                <span class="mpm-effort-val">{orchSubEffort.label}</span>
              </div>
              <div
                class="mpm-slider-track"
                role="radiogroup"
                aria-label="Sub-agent effort"
                tabindex="-1"
                onkeydown={(e) =>
                  handleSliderKeydown(
                    e,
                    orchSubEfforts,
                    orchSubEffortIndex,
                    setOrchSubEffort,
                    orchSubEffortStopEls
                  )}
              >
                <div class="mpm-slider-fill" style:width={orchSubSliderFillWidth}></div>
                <div class="mpm-slider-stops">
                  {#each orchSubEfforts as opt, idx (opt.id)}
                    {@const checked = opt.id === orchSubEffort.id}
                    <button
                      type="button"
                      class="mpm-stop"
                      class:active={checked}
                      role="radio"
                      aria-checked={checked}
                      aria-label={`Sub-agent ${opt.label} effort`}
                      tabindex={idx === orchSubEffortIndex ? 0 : -1}
                      title={opt.label}
                      bind:this={orchSubEffortStopEls[idx]}
                      onclick={() => setOrchSubEffort(opt)}
                    >
                      <span class="mpm-dot" class:active={checked}></span>
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          {/if}
        </div>
      </div>
    {/if}
    </div>
  </Popover>
</div>

<style>
  .mpm-anchor {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }

  .mpm-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 7px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid transparent;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    font-family: inherit;
    cursor: pointer;
    transition:
      background var(--dur-fast, 100ms) var(--ease-out, ease),
      color var(--dur-fast, 100ms) var(--ease-out, ease);
    min-width: 0;
    max-width: 300px;
    overflow: hidden;
    white-space: nowrap;
  }

  .mpm-trigger.compact {
    height: 26px;
    padding: 0 7px;
    font-size: 12px;
  }

  .mpm-trigger:hover,
  .mpm-trigger.open {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .mpm-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .mpm-name {
    min-width: 0;
    color: inherit;
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mpm-trigger :global(.mpm-perm-shield) {
    display: none;
    flex-shrink: 0;
  }

  /* Effort & permission text stay in aria-label/title; compact progressively so the toolbar stays on one line. */
  @container composer (max-width: 620px) {
    .mpm-trigger {
      max-width: 240px;
      padding: 0 6px;
      gap: 4px;
      font-size: 12px;
    }
  }

  @container composer (max-width: 510px) {
    .mpm-trigger {
      max-width: 200px;
      padding: 0 5px;
      gap: 4px;
    }

    .mpm-effort,
    .mpm-perm-label {
      display: none;
    }

    .mpm-trigger :global(.mpm-perm-shield) {
      display: inline;
    }

    .mpm-trigger :global(.mpm-perm-badge) {
      padding: 0 4px;
      gap: 0;
    }
  }

  @container composer (max-width: 380px) {
    .mpm-trigger {
      padding: 0 4px;
      gap: 3px;
    }
  }

  .mpm-effort {
    color: var(--text-muted);
    font-weight: 400;
    flex-shrink: 0;
  }

  .mpm-trigger:hover .mpm-effort,
  .mpm-trigger.open .mpm-effort {
    color: var(--text-secondary);
  }

  .mpm-trigger :global(.mpm-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .mpm-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 2px;
  }

  .mpm-search-wrap {
    padding: 2px 2px 4px;
  }

  .mpm-list {
    display: flex;
    flex-direction: column;
    gap: 1px;
    max-height: 260px;
    overflow-y: auto;
    border-radius: 8px;
    outline: none;
  }

  .mpm-list:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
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
    gap: 6px;
    min-height: var(--row-h, 32px);
    padding: 0 10px 0 6px;
    border-radius: 8px;
    background: transparent;
    color: var(--text-primary);
    font-size: 13.5px;
    font-weight: 450;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast, 100ms) var(--ease-out, ease);
    user-select: none;
  }

  .mpm-item.selected {
    color: var(--text-strong);
    font-weight: 500;
  }

  /* Keyboard/hover highlight is a quiet fill; selection is carried by the ✓ alone. */
  .mpm-item:hover,
  .mpm-item.highlighted {
    background: var(--bg-surface-hover);
  }

  .mpm-check-slot {
    width: 16px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .mpm-body :global(.mpm-check) {
    color: var(--text-strong);
  }

  .mpm-item-left {
    flex: 1;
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
    font-size: 12px;
    color: var(--text-muted);
    font-weight: 400;
    flex-shrink: 0;
  }

  .mpm-divider {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  .mpm-group {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .mpm-group + .mpm-group {
    margin-top: 4px;
  }

  .mpm-group-hdr {
    padding: 6px 10px 2px;
    font-size: var(--text-xs);
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--text-muted);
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
    color: var(--text-primary);
    font-size: 12px;
    line-height: 1.35;
  }

  .mpm-effort-section {
    padding: 4px 8px 6px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .mpm-effort-hdr {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    font-size: 12.5px;
    padding: 0 2px;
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

  .mpm-slider-track[aria-disabled='true'] {
    opacity: 0.55;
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

  .mpm-stop:focus-visible {
    outline: none;
  }

  .mpm-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--text-muted);
    transition:
      transform 0.12s ease,
      background 0.12s ease,
      width 0.12s ease,
      height 0.12s ease;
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

  .mpm-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: var(--row-h, 32px);
    padding: 0 8px 0 9px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast, 100ms) var(--ease-out, ease);
  }

  .mpm-row:hover,
  .mpm-row.expanded {
    background: var(--bg-surface-hover);
  }

  .mpm-row:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .mpm-row :global(.mpm-row-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .mpm-row :global(.mpm-row-ico.bypass) {
    color: var(--warning);
  }

  .mpm-row-label {
    flex: 1;
    min-width: 0;
  }

  .mpm-row-value {
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 140px;
  }

  .mpm-row-value.bypass {
    color: var(--warning);
  }

  .mpm-row :global(.mpm-row-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
    transition: transform var(--dur-fast, 100ms) var(--ease-out, ease);
  }

  .mpm-row.expanded :global(.mpm-row-caret) {
    transform: rotate(90deg);
  }

  .mpm-sub {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: 0 0 2px 14px;
    padding-left: 6px;
    border-left: 1px solid var(--border-subtle);
    outline: none;
  }

  .mpm-sub-item {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 6px 8px 6px 4px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast, 100ms) var(--ease-out, ease);
  }

  .mpm-sub-item .mpm-check-slot {
    height: 17px;
  }

  .mpm-sub-item:hover {
    background: var(--bg-surface-hover);
  }

  .mpm-sub-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
    background: var(--bg-surface-hover);
  }

  .mpm-sub-item[aria-checked='true'] {
    color: var(--text-strong);
    font-weight: 500;
  }

  .mpm-sub-item.bypass .mpm-sub-name {
    color: var(--warning);
  }

  .mpm-sub-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .mpm-sub-name {
    line-height: 17px;
  }

  .mpm-sub-desc {
    font-size: 11.5px;
    font-weight: 400;
    line-height: 1.35;
    color: var(--text-muted);
  }

  .mpm-layout {
    display: flex;
    flex-direction: row;
    align-items: stretch;
  }

  .mpm-layout.wide .mpm-body {
    width: 280px;
    flex-shrink: 0;
  }

  .mpm-trigger :global(.mpm-orch-ico) {
    color: var(--accent);
    flex-shrink: 0;
  }

  .mpm-orch-row.selected {
    color: var(--text-strong);
    font-weight: 500;
  }

  .mpm-orch-row :global(.mpm-orch-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .mpm-orch-pane {
    flex: 1;
    min-width: 260px;
    border-left: 1px solid var(--border-subtle);
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-height: 420px;
    overflow-y: auto;
  }

  .mpm-orch-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .mpm-orch-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px;
  }

  .mpm-orch-title {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .mpm-orch-badge {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .mpm-orch-list {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .mpm-orch-opt {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px 5px 4px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--dur-fast, 100ms) var(--ease-out, ease);
  }

  .mpm-orch-opt:hover {
    background: var(--bg-surface-hover);
  }

  .mpm-orch-opt:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .mpm-orch-opt.active {
    color: var(--text-strong);
    font-weight: 500;
  }

  .mpm-orch-opt-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .mpm-orch-effort {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 4px 4px 2px;
  }

  .mpm-orch-effort-hdr {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    font-size: 12px;
    padding: 0 2px;
  }

  .mpm-orch-effort-label {
    color: var(--text-muted);
  }

  @media (max-width: 640px) {
    .mpm-layout.wide {
      flex-direction: column;
    }
    .mpm-layout.wide .mpm-body {
      width: auto;
    }
    .mpm-orch-pane {
      border-left: none;
      border-top: 1px solid var(--border-subtle);
      min-width: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .mpm-trigger,
    .mpm-item,
    .mpm-row,
    .mpm-sub-item,
    .mpm-orch-opt,
    .mpm-row :global(.mpm-row-caret),
    .mpm-slider-fill,
    .mpm-dot {
      transition: none;
    }
  }
</style>
