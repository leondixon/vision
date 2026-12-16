<script lang="ts">
  import {
    Check,
    ChevronRight,
    Hash,
    ImagePlus,
    MessageSquarePlus,
    Plus,
    Shield,
    SquareSlash,
    Ticket,
    Zap
  } from 'lucide-svelte';
  import { Kbd, Popover } from '../ui';
  import { getPermissionModesForAgent, resolveActivePermissionMode } from '../../permissions';
  import { store } from '../../stores/app.svelte';

  interface Props {
    /** A native file picker is open. */
    picking: boolean;
    busy: boolean;
    canStartSideChat: boolean;
    attachShortcutLabel: string;
    attachKeyShortcuts: string;
    onAddFiles: () => void;
    onInsertSlash: () => void;
    onInsertAt: () => void;
    onStartSideChat: () => void;
  }

  let {
    picking,
    busy,
    canStartSideChat,
    attachShortcutLabel,
    attachKeyShortcuts,
    onAddFiles,
    onInsertSlash,
    onInsertAt,
    onStartSideChat
  }: Props = $props();

  const uid = $props.id();
  const menuId = `composer-plus-menu-${uid}`;
  const permGroupId = `composer-plus-perm-${uid}`;

  let open = $state(false);
  let permOpen = $state(false);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let panelEl = $state<HTMLDivElement | null>(null);

  const permissionModes = $derived(
    getPermissionModesForAgent(store.activeAgentId, store.providerModels, store.agents)
  );
  const activePermissionMode = $derived(
    resolveActivePermissionMode(store.activeAgentId, store.settings, store.providerModels, store.agents)
  );

  function menuItems(): HTMLButtonElement[] {
    return Array.from(
      panelEl?.querySelectorAll<HTMLButtonElement>(
        'button[role="menuitem"], button[role="menuitemradio"]'
      ) ?? []
    );
  }

  function openMenu(focus: 'first' | 'last' = 'first') {
    open = true;
    permOpen = false;
    requestAnimationFrame(() => {
      const items = menuItems();
      (focus === 'last' ? items[items.length - 1] : items[0])?.focus();
    });
  }

  function closeMenu(restoreFocus = false) {
    open = false;
    permOpen = false;
    if (restoreFocus) requestAnimationFrame(() => triggerEl?.focus());
  }

  function handleTriggerKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      openMenu(e.key === 'ArrowUp' ? 'last' : 'first');
    }
  }

  function handleMenuKeydown(e: KeyboardEvent) {
    const items = menuItems();
    if (items.length === 0) return;
    const active = document.activeElement as HTMLButtonElement | null;
    const idx = active ? items.indexOf(active) : -1;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      items[idx < 0 ? 0 : (idx + 1) % items.length]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      items[idx <= 0 ? items.length - 1 : idx - 1]?.focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      items[0]?.focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      items[items.length - 1]?.focus();
    } else if (e.key === 'Tab') {
      e.preventDefault();
      closeMenu(true);
    } else if (e.key === 'ArrowRight' && active?.dataset.plusPerm !== undefined && !permOpen) {
      e.preventDefault();
      togglePerm(true);
    } else if (e.key === 'ArrowLeft' && permOpen) {
      e.preventDefault();
      permOpen = false;
      requestAnimationFrame(() => panelEl?.querySelector<HTMLButtonElement>('[data-plus-perm]')?.focus());
    }
  }

  function togglePerm(focusChecked: boolean) {
    permOpen = !permOpen;
    if (!permOpen || !focusChecked) return;
    requestAnimationFrame(() => {
      const group = panelEl?.querySelector<HTMLElement>(`#${permGroupId}`);
      const radios = Array.from(
        group?.querySelectorAll<HTMLButtonElement>('button[role="menuitemradio"]') ?? []
      );
      (radios.find((r) => r.getAttribute('aria-checked') === 'true') ?? radios[0])?.focus();
    });
  }

  function addFiles() {
    if (picking) return;
    closeMenu();
    onAddFiles();
  }

  function openDrawer(tab: 'linear' | 'slack') {
    closeMenu();
    store.openContextDrawer(tab);
  }

  function insertSlash() {
    closeMenu();
    onInsertSlash();
  }

  function insertAt() {
    closeMenu();
    onInsertAt();
  }

  function pickPermission(modeId: string) {
    void store.setPermissionMode(modeId, store.activeAgentId);
    closeMenu(true);
  }

  function startSideChat() {
    if (!canStartSideChat) return;
    closeMenu();
    onStartSideChat();
  }
</script>

<button
  bind:this={triggerEl}
  type="button"
  class="plus-btn"
  class:picking
  class:open
  aria-haspopup="menu"
  aria-expanded={open}
  aria-controls={open ? menuId : undefined}
  aria-busy={busy ? 'true' : undefined}
  aria-label="Add files, context, and more"
  title="Add files, context, and more"
  onclick={() => (open ? closeMenu() : openMenu())}
  onkeydown={handleTriggerKeydown}
>
  <Plus size={16} aria-hidden="true" />
</button>

<Popover
  {open}
  anchorEl={triggerEl}
  onClose={closeMenu}
  id={menuId}
  popoverKey={menuId}
  placement="top"
  offset={8}
  role="menu"
  ariaLabel="Add to message"
  minWidth="260px"
  maxWidth="260px"
  onkeydown={handleMenuKeydown}
  bind:panelEl
>
  <button
    type="button"
    class="plus-item"
    role="menuitem"
    tabindex="-1"
    aria-keyshortcuts={attachKeyShortcuts}
    aria-disabled={picking ? 'true' : undefined}
    onclick={addFiles}
  >
    <ImagePlus size={15} class="plus-item-ico" aria-hidden="true" />
    <span class="plus-item-label">Add files or photos</span>
    <Kbd size="xs" aria-hidden="true">{attachShortcutLabel}</Kbd>
  </button>
  <button type="button" class="plus-item" role="menuitem" tabindex="-1" onclick={insertAt}>
    <Ticket size={15} class="plus-item-ico" aria-hidden="true" />
    <span class="plus-item-label">Mention Linear issue</span>
    <Kbd size="xs" aria-hidden="true">@</Kbd>
  </button>
  <button type="button" class="plus-item" role="menuitem" tabindex="-1" onclick={() => openDrawer('linear')}>
    <Ticket size={15} class="plus-item-ico" aria-hidden="true" />
    <span class="plus-item-label">Browse Linear issues</span>
  </button>
  <button type="button" class="plus-item" role="menuitem" tabindex="-1" onclick={() => openDrawer('slack')}>
    <Hash size={15} class="plus-item-ico" aria-hidden="true" />
    <span class="plus-item-label">Attach Slack message</span>
  </button>

  <div class="plus-sep" role="separator"></div>

  <button type="button" class="plus-item" role="menuitem" tabindex="-1" onclick={insertSlash}>
    <SquareSlash size={15} class="plus-item-ico" aria-hidden="true" />
    <span class="plus-item-label">Slash commands</span>
    <Kbd size="xs" aria-hidden="true">/</Kbd>
  </button>
  {#if permissionModes.length > 0}
    <button
      type="button"
      class="plus-item"
      class:expanded={permOpen}
      role="menuitem"
      tabindex="-1"
      data-plus-perm
      aria-expanded={permOpen}
      aria-controls={permOpen ? permGroupId : undefined}
      aria-label={`Permission mode: ${activePermissionMode.name}`}
      onclick={(e) => togglePerm(e.detail === 0)}
    >
      {#if activePermissionMode.isBypass}
        <Zap size={15} class="plus-item-ico bypass" aria-hidden="true" />
      {:else}
        <Shield size={15} class="plus-item-ico" aria-hidden="true" />
      {/if}
      <span class="plus-item-label">Permission mode</span>
      <span class="plus-item-value" class:bypass={Boolean(activePermissionMode.isBypass)}>
        {activePermissionMode.shortLabel ?? activePermissionMode.name}
      </span>
      <ChevronRight size={13} class="plus-item-caret" aria-hidden="true" />
    </button>
    {#if permOpen}
      <div id={permGroupId} class="plus-sub" role="group" aria-label="Permission mode">
        {#each permissionModes as mode (mode.id)}
          {@const checked = mode.id === activePermissionMode.id}
          <button
            type="button"
            class="plus-item plus-sub-item"
            class:bypass={Boolean(mode.isBypass)}
            role="menuitemradio"
            tabindex="-1"
            aria-checked={checked}
            title={mode.description || undefined}
            onclick={() => pickPermission(mode.id)}
          >
            <span class="plus-check-slot" aria-hidden="true">
              {#if checked}<Check size={13} />{/if}
            </span>
            <span class="plus-item-label">{mode.name}</span>
          </button>
        {/each}
      </div>
    {/if}
  {/if}

  <div class="plus-sep" role="separator"></div>

  <button
    type="button"
    class="plus-item"
    role="menuitem"
    tabindex="-1"
    aria-disabled={canStartSideChat ? undefined : 'true'}
    title={canStartSideChat ? undefined : 'Send a message first to start a side chat'}
    onclick={startSideChat}
  >
    <MessageSquarePlus size={15} class="plus-item-ico" aria-hidden="true" />
    <span class="plus-item-label">Start side chat</span>
  </button>
</Popover>

<style>
  .plus-btn {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), transform var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  @container composer (max-width: 380px) {
    .plus-btn {
      width: 26px;
      height: 26px;
    }
  }

  .plus-btn:hover,
  .plus-btn.open,
  .plus-btn.picking {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .plus-btn:active {
    transform: scale(0.92);
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .plus-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .plus-btn :global(svg) {
    transition: transform var(--dur-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-btn.open :global(svg) {
    transform: rotate(45deg);
  }

  .plus-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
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
    transition: background var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-item:hover,
  .plus-item:focus-visible,
  .plus-item.expanded {
    background: var(--bg-surface-hover);
  }

  .plus-item:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .plus-item[aria-disabled='true'] {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .plus-item :global(.plus-item-ico) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .plus-item :global(.plus-item-ico.bypass),
  .plus-item-value.bypass,
  .plus-sub-item.bypass .plus-item-label {
    color: var(--warning);
  }

  .plus-item-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plus-item-value {
    color: var(--text-muted);
    font-size: 12px;
    max-width: 90px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .plus-item :global(.plus-item-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
    transition: transform var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .plus-item.expanded :global(.plus-item-caret) {
    transform: rotate(90deg);
  }

  .plus-sub {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: 1px 0 2px 17px;
    padding-left: 6px;
    border-left: 1px solid var(--border-subtle);
  }

  .plus-sub-item {
    min-height: 28px;
    gap: 6px;
    padding-left: 4px;
  }

  .plus-sub-item[aria-checked='true'] {
    color: var(--text-strong);
    font-weight: 500;
  }

  .plus-check-slot {
    width: 15px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
  }

  .plus-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 6px;
  }

  @media (prefers-reduced-motion: reduce) {
    .plus-item,
    .plus-btn,
    .plus-btn :global(svg),
    .plus-item :global(.plus-item-caret) {
      transition: none;
    }
  }
</style>
