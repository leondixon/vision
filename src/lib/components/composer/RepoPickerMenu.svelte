<script lang="ts">
  import { Folder, Pencil, Plus } from 'lucide-svelte';
  import { IconButton, Popover } from '../ui';
  import { store } from '../../stores/app.svelte';

  const uid = $props.id();
  const popoverKey = `repo-picker-${uid}`;

  let open = $state(false);
  let triggerEl = $state<HTMLButtonElement | null>(null);
  let panelEl = $state<HTMLDivElement | null>(null);

  const activeProject = $derived(store.activeProject);

  function menuItems(): HTMLButtonElement[] {
    return Array.from(
      panelEl?.querySelectorAll<HTMLButtonElement>(
        'button[role="menuitemradio"], button[role="menuitem"]'
      ) ?? []
    );
  }

  function toggle() {
    open = !open;
    if (!open) return;
    requestAnimationFrame(() => {
      const first = panelEl?.querySelector<HTMLButtonElement>(
        'button[role="menuitemradio"][aria-checked="true"], button[role="menuitemradio"], button[role="menuitem"]'
      );
      (first ?? panelEl)?.focus();
    });
  }

  function close(restoreFocus = false) {
    open = false;
    if (restoreFocus) requestAnimationFrame(() => triggerEl?.focus());
  }

  function selectProject(id: string | null) {
    void store.setProject(id);
    close(true);
  }

  function openProjectModal(openModal: () => void) {
    // The menu item unmounts with the menu; park focus on the trigger so the modal's
    // focus trap restores to it on close instead of dropping focus to <body>.
    open = false;
    triggerEl?.focus();
    openModal();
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
    }
  }
</script>

<div class="repo-anchor">
  <button
    bind:this={triggerEl}
    type="button"
    class="repo-trigger"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-label={activeProject ? `Workspace folder: ${activeProject.name}` : 'Select workspace folder'}
    title={activeProject ? activeProject.name : 'Select workspace folder'}
    onclick={toggle}
  >
    <Folder size={14} class="repo-ico" />
    <span class="repo-label">{activeProject ? activeProject.name : 'No repo'}</span>
  </button>

  <Popover
    {open}
    anchorEl={triggerEl}
    onClose={close}
    {popoverKey}
    placement="top"
    offset={8}
    role="menu"
    ariaLabel="Select repository"
    minWidth="210px"
    onkeydown={handleMenuKeydown}
    bind:panelEl
  >
    <div class="repo-menu">
      <button
        type="button"
        class="repo-item"
        class:active={!activeProject}
        role="menuitemradio"
        aria-checked={!activeProject}
        onclick={() => selectProject(null)}
      >
        <span>No repo</span>
      </button>
      {#each store.projects as proj (proj.id)}
        <div class="repo-row" role="none" class:active={activeProject?.id === proj.id}>
          <button
            type="button"
            class="repo-item"
            role="menuitemradio"
            aria-checked={activeProject?.id === proj.id}
            onclick={() => selectProject(proj.id)}
          >
            <span class="repo-dot" style:background={proj.color}></span>
            <span class="repo-item-name">{proj.name}</span>
          </button>
          <IconButton
            size="xs"
            class="repo-edit-btn"
            role="menuitem"
            ariaLabel={`Edit ${proj.name}`}
            title="Edit repo"
            onclick={(e) => {
              e.stopPropagation();
              openProjectModal(() => store.openEditProject(proj));
            }}
          >
            <Pencil size={12} aria-hidden="true" />
          </IconButton>
        </div>
      {/each}
      <div class="repo-sep" role="separator"></div>
      <button
        type="button"
        class="repo-item add"
        role="menuitem"
        onclick={() => openProjectModal(() => store.openCreateProject())}
      >
        <Plus size={12} />
        <span>Add repo folder…</span>
      </button>
    </div>
  </Popover>
</div>

<style>
  .repo-anchor {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }

  .repo-trigger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 6px;
    border-radius: 8px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 450;
    font-family: inherit;
    cursor: pointer;
    min-width: 0;
    max-width: 160px;
    overflow: hidden;
    transition: background var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .repo-trigger:hover,
  .repo-trigger[aria-expanded='true'] {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .repo-trigger:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .repo-trigger :global(.repo-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  @container composer (max-width: 620px) {
    .repo-trigger {
      max-width: 120px;
      padding: 0 5px;
      gap: 4px;
      font-size: 12px;
    }
  }

  @container composer (max-width: 510px) {
    .repo-trigger {
      max-width: 100px;
    }
  }

  @container composer (max-width: 380px) {
    .repo-trigger {
      width: 26px;
      height: 26px;
      padding: 0;
      justify-content: center;
    }

    .repo-label {
      display: none;
    }
  }

  .repo-label,
  .repo-item-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Caps the list like the pre-Popover menu so long repo lists scroll instead of filling the viewport. */
  .repo-menu {
    max-height: 252px;
    overflow-y: auto;
  }

  .repo-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .repo-row {
    display: flex;
    align-items: center;
    border-radius: 8px;
  }

  .repo-row:hover {
    background: var(--bg-surface-hover);
  }

  .repo-row.active {
    background: var(--bg-selected);
  }

  .repo-row .repo-item {
    flex: 1;
    min-width: 0;
  }

  .repo-row .repo-item:hover {
    background: transparent;
  }

  .repo-row :global(.repo-edit-btn) {
    margin-right: 4px;
    opacity: 0;
  }

  .repo-row:hover :global(.repo-edit-btn),
  .repo-row:focus-within :global(.repo-edit-btn) {
    opacity: 1;
  }

  .repo-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 9px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 13px;
    cursor: pointer;
    text-align: left;
  }

  .repo-item:hover {
    background: var(--bg-surface-hover);
  }

  .repo-item.active {
    background: var(--bg-surface-active);
  }

  .repo-item.add {
    color: var(--text-secondary);
  }

  .repo-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px;
  }
</style>
