<script lang="ts">
  import { untrack } from 'svelte';
  import { ChevronDown, ChevronRight, Check, Gauge, Shield, Zap } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import {
    buildUnifiedModelFamilies,
    findFamilyForModel,
    parseModelEffort,
    resolveEffortForModel,
    resolveModelForEffort,
    type EffortVariant,
    type ModelFamily
  } from '../models';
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
  let highlightedIndex = $state(0);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let listboxEl = $state<HTMLDivElement | null>(null);
  let effortRowEl = $state<HTMLButtonElement | null>(null);
  let permRowEl = $state<HTMLButtonElement | null>(null);
  let effortSubEl = $state<HTMLDivElement | null>(null);
  let permSubEl = $state<HTMLDivElement | null>(null);
  let expandedSection = $state<'effort' | 'permissions' | null>(null);

  // Claude-style: short lists stay clean; search only earns its space once the list is long.
  const SEARCH_THRESHOLD = 8;
  const SHORTCUT_COUNT = 4;
  const POPOVER_WIDTH = 'min(296px, calc(100vw - 20px))';

  const instanceUid = Math.random().toString(36).slice(2, 8);
  const pickerKey = `model-picker-${instanceUid}`;
  const effortSubId = `mpm-effort-sub-${instanceUid}`;
  const permSubId = `mpm-perm-sub-${instanceUid}`;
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

  const showSearch = $derived(families.length > SEARCH_THRESHOLD);
  const showShortcuts = $derived(!showSearch);

  const supportedEfforts = $derived<EffortVariant[]>(activeFamily?.supportedEfforts ?? []);

  const activeEffortVariant = $derived<EffortVariant | null>(
    resolveEffortForModel(selectedModelId, activeFamily, store.effort)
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
    collapseSection(true);
  }

  function pickPermissionMode(modeId: string) {
    void store.setPermissionMode(modeId, activeAgentId);
    collapseSection(true);
  }

  function sectionRow(section: 'effort' | 'permissions') {
    return section === 'effort' ? effortRowEl : permRowEl;
  }

  function subItems(section: 'effort' | 'permissions'): HTMLButtonElement[] {
    const el = section === 'effort' ? effortSubEl : permSubEl;
    return Array.from(el?.querySelectorAll<HTMLButtonElement>('[role="menuitemradio"]') ?? []);
  }

  function expandSection(section: 'effort' | 'permissions', focusItem: boolean) {
    expandedSection = section;
    if (!focusItem) return;
    requestAnimationFrame(() => {
      const items = subItems(section);
      (items.find((el) => el.getAttribute('aria-checked') === 'true') ?? items[0])?.focus();
    });
  }

  function collapseSection(restoreFocus: boolean) {
    const section = expandedSection;
    expandedSection = null;
    if (restoreFocus && section) requestAnimationFrame(() => sectionRow(section)?.focus());
  }

  function toggleSection(section: 'effort' | 'permissions', e: MouseEvent) {
    if (expandedSection === section) collapseSection(false);
    // detail === 0 means keyboard activation (Enter/Space): move focus into the submenu.
    else expandSection(section, e.detail === 0);
  }

  function handleRowKeydown(section: 'effort' | 'permissions', e: KeyboardEvent) {
    if (e.key === 'ArrowRight' || (e.key === 'ArrowDown' && expandedSection === section)) {
      e.preventDefault();
      expandSection(section, true);
    } else if (e.key === 'ArrowLeft' && expandedSection === section) {
      e.preventDefault();
      collapseSection(true);
    }
  }

  function handleSubmenuKeydown(section: 'effort' | 'permissions', e: KeyboardEvent) {
    const items = subItems(section);
    if (items.length === 0) return;
    const idx = items.indexOf(document.activeElement as HTMLButtonElement);
    let next: number | null = null;
    if (e.key === 'ArrowDown') next = idx < 0 ? 0 : (idx + 1) % items.length;
    else if (e.key === 'ArrowUp') next = idx <= 0 ? items.length - 1 : idx - 1;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = items.length - 1;
    else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      collapseSection(true);
      return;
    }
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation();
    items[next]?.focus();
  }

  function closeMenu(restoreFocus = false) {
    open = false;
    if (restoreFocus) requestAnimationFrame(() => triggerEl?.focus());
  }

  function toggleMenu() {
    open = !open;
    if (open) {
      search = '';
      expandedSection = null;
      const activeIdx = families.findIndex(
        (f) => f.key === activeFamily?.key && f.agentId === activeFamily?.agentId
      );
      highlightedIndex = activeIdx >= 0 ? activeIdx : 0;
      requestAnimationFrame(() => (searchInputEl ?? listboxEl)?.focus());
    }
  }

  $effect(() => {
    if (!open || !expandedSection) return;
    return untrack(() =>
      registerEscapeLayer(`model-picker-sub-${instanceUid}`, () => collapseSection(true))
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
        highlightedIndex = (highlightedIndex + 1) % filteredFamilies.length;
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredFamilies.length > 0) {
        highlightedIndex =
          (highlightedIndex - 1 + filteredFamilies.length) % filteredFamilies.length;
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
    <span class="mpm-name">{activeFamilyLabel}</span>
    {#if activeEffortVariant}
      <span class="mpm-effort">{activeEffortVariant.label}</span>
    {/if}
    {#if showPermissions && activePermissionMode.id !== 'default'}
      <Badge size="xs" pill tone={activePermissionMode.isBypass ? 'warning' : 'neutral'}>
        {#if activePermissionMode.isBypass}
          <Zap size={10} aria-hidden="true" />
        {/if}
        <span>{activePermissionMode.shortLabel ?? activePermissionMode.name}</span>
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
    minWidth={POPOVER_WIDTH}
    maxWidth={POPOVER_WIDTH}
    onkeydown={handleMenuKeydown}
  >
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
                {@const crossAgent = switchesAgent(fam)}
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
                  aria-keyshortcuts={showShortcuts && idx < SHORTCUT_COUNT ? String(idx + 1) : undefined}
                  tabindex="-1"
                  title={streamLocked ? STREAMING_NOTICE : undefined}
                  onmouseenter={() => (highlightedIndex = idx)}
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
                  {#if crossAgent}
                    <Badge size="xs" tone="warning" pill>Switches agent · new session</Badge>
                  {:else if showShortcuts && idx < SHORTCUT_COUNT}
                    <Kbd aria-hidden="true">{idx + 1}</Kbd>
                  {/if}
                </div>
              {/each}
            </div>
          {/each}
        {/if}
      </div>

      {#if supportedEfforts.length >= 2 && activeEffortVariant}
        <div class="mpm-divider" role="separator"></div>

        <button
          bind:this={effortRowEl}
          type="button"
          class="mpm-row"
          class:expanded={expandedSection === 'effort'}
          aria-haspopup="menu"
          aria-expanded={expandedSection === 'effort'}
          aria-controls={effortSubId}
          aria-label={`Effort: ${activeEffortVariant.label}`}
          onclick={(e) => toggleSection('effort', e)}
          onkeydown={(e) => handleRowKeydown('effort', e)}
        >
          <Gauge size={13} class="mpm-row-ico" aria-hidden="true" />
          <span class="mpm-row-label">Effort</span>
          <span class="mpm-row-value">{activeEffortVariant.label}</span>
          <ChevronRight size={13} class="mpm-row-caret" aria-hidden="true" />
        </button>

        {#if expandedSection === 'effort'}
          <div
            bind:this={effortSubEl}
            id={effortSubId}
            class="mpm-sub"
            role="menu"
            aria-label={`Reasoning effort for ${activeFamilyLabel}`}
            tabindex="-1"
            onkeydown={(e) => handleSubmenuKeydown('effort', e)}
          >
            {#each supportedEfforts as opt (opt.id)}
              {@const checked = opt.id === activeEffortVariant.id}
              <button
                type="button"
                class="mpm-sub-item"
                role="menuitemradio"
                aria-checked={checked}
                aria-disabled={streamLocked || undefined}
                tabindex="-1"
                title={streamLocked ? STREAMING_NOTICE : undefined}
                onclick={() => pickEffortVariant(opt)}
              >
                <span class="mpm-check-slot" aria-hidden="true">
                  {#if checked}<Check size={13} class="mpm-check" />{/if}
                </span>
                <span class="mpm-sub-name">{opt.label}</span>
              </button>
            {/each}
          </div>
        {/if}
      {/if}

      {#if showPermissions && permissionModes.length > 0}
        {#if !(supportedEfforts.length >= 2 && activeEffortVariant)}
          <div class="mpm-divider" role="separator"></div>
        {/if}

        <button
          bind:this={permRowEl}
          type="button"
          class="mpm-row"
          class:expanded={expandedSection === 'permissions'}
          aria-haspopup="menu"
          aria-expanded={expandedSection === 'permissions'}
          aria-controls={permSubId}
          aria-label={`Permissions: ${activePermissionMode.name}`}
          onclick={(e) => toggleSection('permissions', e)}
          onkeydown={(e) => handleRowKeydown('permissions', e)}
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

        {#if expandedSection === 'permissions'}
          <div
            bind:this={permSubEl}
            id={permSubId}
            class="mpm-sub"
            role="menu"
            aria-label="Permissions mode"
            tabindex="-1"
            onkeydown={(e) => handleSubmenuKeydown('permissions', e)}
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
    gap: 6px;
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    background: transparent;
    border: 1px solid transparent;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    font-family: inherit;
    cursor: pointer;
    transition:
      background var(--dur-fast, 100ms) var(--ease-out, ease),
      color var(--dur-fast, 100ms) var(--ease-out, ease);
    min-width: 0;
    max-width: 380px;
    overflow: hidden;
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

  /* Effort stays in the trigger's aria-label/title; drop the visible text when the composer is tight. */
  @container composer (max-width: 520px) {
    .mpm-trigger {
      max-width: 200px;
    }

    .mpm-effort {
      display: none;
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
    border: 1px solid var(--warning-border);
    color: var(--text-primary);
    font-size: 12px;
    line-height: 1.35;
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

  .mpm-sub-item[aria-disabled='true'] {
    opacity: 0.55;
    cursor: not-allowed;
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

  @media (prefers-reduced-motion: reduce) {
    .mpm-trigger,
    .mpm-item,
    .mpm-row,
    .mpm-sub-item,
    .mpm-row :global(.mpm-row-caret) {
      transition: none;
    }
  }
</style>
