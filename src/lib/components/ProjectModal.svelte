<script lang="ts">
  import { FolderOpen, X, Trash2 } from 'lucide-svelte';
  import { BOT_SWATCHES } from '../colors';
  import { focusTrap } from '../focusTrap';
  import { store } from '../stores/app.svelte';

  let swatchesEl = $state<HTMLDivElement | null>(null);

  const editing = $derived(store.editingProject);

  let name = $state(store.editingProject?.name ?? '');
  let path = $state(store.editingProject?.path ?? '');
  let description = $state(store.editingProject?.description ?? '');
  let color = $state(store.editingProject?.color ?? '#1884fc');
  let saving = $state(false);
  let deleting = $state(false);

  const canSubmit = $derived(Boolean(name.trim() && !saving && !deleting));

  function closeModal() {
    if (saving || deleting) return;
    store.projectModalOpen = false;
    store.editingProject = null;
  }

  async function pickFolder() {
    if (!window.clankers?.pickDirectory) return;
    try {
      const picked = await window.clankers.pickDirectory();
      if (picked) {
        path = picked;
        if (!name.trim()) {
          const base = picked.split(/[\\/]/).filter(Boolean).pop();
          if (base) name = base;
        }
      }
    } catch {
      // ignore
    }
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const trimmedName = name.trim();
    if (!trimmedName || saving || deleting) return;
    saving = true;
    try {
      if (editing) {
        await store.updateProject(editing.id, {
          name: trimmedName,
          description: description.trim(),
          path: path.trim(),
          color
        });
      } else {
        await store.createProject({
          name: trimmedName,
          description: description.trim(),
          path: path.trim() || null,
          color
        });
      }
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to save repo');
    } finally {
      saving = false;
    }
  }

  async function handleDelete() {
    if (!editing || saving || deleting) return;
    deleting = true;
    try {
      await store.deleteProject(editing.id);
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to remove repo');
    } finally {
      deleting = false;
    }
  }

  function handleSwatchKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      nextIdx = (idx + 1) % BOT_SWATCHES.length;
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      nextIdx = (idx - 1 + BOT_SWATCHES.length) % BOT_SWATCHES.length;
    } else if (e.key === 'Home') {
      nextIdx = 0;
    } else if (e.key === 'End') {
      nextIdx = BOT_SWATCHES.length - 1;
    } else {
      return;
    }
    e.preventDefault();
    color = BOT_SWATCHES[nextIdx].hex;
    const radios = swatchesEl?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
    radios?.[nextIdx]?.focus();
  }
  let pointerDownInside = false;

  function handleBackdropPointerDown(e: PointerEvent) {
    pointerDownInside = e.target !== e.currentTarget;
  }

  function handleBackdropClick(e: MouseEvent) {
    const wasInside = pointerDownInside;
    pointerDownInside = false;
    if (e.target === e.currentTarget && !wasInside) {
      closeModal();
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="modal-backdrop"
  onpointerdown={handleBackdropPointerDown}
  onclick={handleBackdropClick}
>
  <div
    use:focusTrap
    class="modal-card"
    role="dialog"
    aria-modal="true"
    aria-labelledby="project-modal-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <header class="modal-header">
      <h2 id="project-modal-title">{editing ? 'Edit Repo Folder' : 'Add Repo Folder'}</h2>
      <button type="button" class="close-btn" onclick={closeModal} aria-label="Close">
        <X size={16} />
      </button>
    </header>

    <form class="modal-form" onsubmit={submit}>
      <div class="field">
        <label for="proj-name">Name</label>
        <input id="proj-name" type="text" bind:value={name} placeholder="my-app" required />
      </div>

      <div class="field">
        <label for="proj-path">Local Folder Path</label>
        <div class="path-row">
          <input
            id="proj-path"
            type="text"
            bind:value={path}
            placeholder="/Users/you/Documents/coding/my-app"
          />
          {#if window.clankers?.pickDirectory}
            <button type="button" class="btn-secondary" onclick={() => void pickFolder()}>
              <FolderOpen size={14} />
              <span>Browse</span>
            </button>
          {/if}
        </div>
      </div>

      <div class="field">
        <label for="proj-desc">Description (optional)</label>
        <input
          id="proj-desc"
          type="text"
          bind:value={description}
          placeholder="Short note about this repo"
        />
      </div>

      <div class="field">
        <span>Color</span>
        <div bind:this={swatchesEl} class="swatches" role="radiogroup" aria-label="Repo color">
          {#each BOT_SWATCHES as sw, idx}
            {@const checked = color === sw.hex}
            <button
              type="button"
              class="swatch"
              class:selected={checked}
              style:background={sw.hex}
              role="radio"
              aria-checked={checked}
              aria-label={sw.id}
              tabindex={checked ? 0 : -1}
              onclick={() => (color = sw.hex)}
              onkeydown={(e) => handleSwatchKeydown(e, idx)}
            ></button>
          {/each}
        </div>
      </div>

      <footer class="modal-footer">
        {#if editing}
          <button
            type="button"
            class="btn-danger"
            disabled={deleting || saving}
            onclick={() => void handleDelete()}
          >
            <Trash2 size={13} />
            <span>{deleting ? 'Removing…' : 'Remove'}</span>
          </button>
        {:else}
          <div></div>
        {/if}

        <div class="footer-right">
          <button type="button" class="btn-secondary" onclick={closeModal}>Cancel</button>
          <button type="submit" class="btn-primary" disabled={!canSubmit}>
            {saving ? 'Saving…' : editing ? 'Save' : 'Add Repo'}
          </button>
        </div>
      </footer>
    </form>
  </div>
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.55);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 400;
    padding: 20px;
    -webkit-app-region: no-drag;
  }

  .modal-card {
    width: 100%;
    max-width: 460px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    overflow: hidden;
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.5);
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .modal-header h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .modal-form {
    padding: 16px 18px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .field input {
    width: 100%;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 13.5px;
  }

  .path-row {
    display: flex;
    gap: 8px;
  }

  .swatches {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .swatch {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid transparent;
    cursor: pointer;
  }

  .swatch.selected {
    border-color: var(--text-strong);
    transform: scale(1.1);
  }

  .modal-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 6px;
  }

  .footer-right {
    display: flex;
    gap: 8px;
  }

  .btn-primary,
  .btn-secondary,
  .btn-danger {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 7px 13px;
    border-radius: 8px;
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-primary {
    background: var(--accent-color);
    color: #fff;
    border: none;
  }

  .btn-primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .btn-secondary {
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
  }

  .btn-danger {
    background: transparent;
    border: 1px solid rgba(229, 72, 77, 0.4);
    color: var(--danger);
  }
</style>
