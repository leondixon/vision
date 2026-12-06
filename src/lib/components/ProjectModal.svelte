<script lang="ts">
  import { Folder, FolderOpen, X, Check, Trash2, BarChart3, RefreshCw } from 'lucide-svelte';
  import { api } from '../api';
  import { BOT_SWATCHES } from '../colors';
  import { store } from '../stores/app.svelte';
  import type { EvalSummaryResponse } from '../types';

  const editing = $derived(store.editingProject);

  let name = $state(store.editingProject?.name ?? '');
  let path = $state(store.editingProject?.path ?? '');
  let description = $state(store.editingProject?.description ?? '');
  let color = $state(store.editingProject?.color ?? '#1884fc');
  let saving = $state(false);
  let deleting = $state(false);
  let evalSummary = $state<EvalSummaryResponse | null>(null);
  let evalLoading = $state(false);
  let evalError = $state<string | null>(null);

  async function loadProjectEval(projectId: string) {
    evalLoading = true;
    evalError = null;
    try {
      evalSummary = await api.getEvalSummary(projectId);
    } catch (e: any) {
      evalError = e?.message || 'Failed to load workspace eval summary';
      evalSummary = null;
    } finally {
      evalLoading = false;
    }
  }

  $effect(() => {
    const pid = editing?.id;
    if (pid) {
      void loadProjectEval(pid);
    } else {
      evalSummary = null;
      evalError = null;
    }
  });

  const slugPreview = $derived.by(() => {
    const s = name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 48);
    return s || 'my-project';
  });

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
      // ignore picker errors
    }
  }

  async function submit() {
    const trimmedName = name.trim();
    if (!trimmedName || saving || deleting) return;
    saving = true;
    try {
      if (editing) {
        await store.updateProject(editing.id, {
          name: trimmedName,
          description: description.trim(),
          path: path.trim() || undefined,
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
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save project');
    } finally {
      saving = false;
    }
  }

  async function handleDelete() {
    if (!editing || saving || deleting) return;
    deleting = true;
    try {
      await store.deleteProject(editing.id);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to remove project');
    } finally {
      deleting = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closeModal();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={closeModal}>
  <div
    class="modal"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <header class="modal-head">
      <div class="head-left">
        <span class="head-ico" style:background="{color}24" style:color={color}>
          <Folder size={16} />
        </span>
        <h3>{editing ? 'Edit Project' : 'New Project'}</h3>
      </div>
      <button
        type="button"
        class="close-btn"
        disabled={saving || deleting}
        onclick={closeModal}
        aria-label="Close"
      >
        <X size={16} />
      </button>
    </header>

    <div class="modal-body">
      <label class="field">
        <span class="lbl">Project Name</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="input selectable"
          autofocus
          placeholder="e.g. Partful, Apples Website, Mobile App"
          bind:value={name}
          onkeydown={(e) => {
            if (e.key === 'Enter' && canSubmit) submit();
          }}
        />
      </label>

      <label class="field">
        <span class="lbl">Folder Path <span class="opt">(optional)</span></span>
        <div class="dir-row">
          <input
            class="input selectable"
            placeholder="~/Clankers/workspaces/{slugPreview}"
            bind:value={path}
          />
          {#if typeof window !== 'undefined' && window.clankers?.pickDirectory}
            <button
              type="button"
              class="dir-browse-btn"
              onclick={pickFolder}
              title="Choose existing folder"
            >
              <FolderOpen size={14} />
              <span>Browse</span>
            </button>
          {/if}
        </div>
        <span class="path-hint">
          {#if path.trim()}
            Bots will read and write files inside <code>{path.trim()}</code>.
          {:else}
            Leave blank to auto-create <code>~/Clankers/workspaces/{slugPreview}</code>.
          {/if}
        </span>
      </label>

      <label class="field">
        <span class="lbl">Description <span class="opt">(optional)</span></span>
        <textarea
          class="textarea selectable"
          rows="2"
          placeholder="What lives in this project?"
          bind:value={description}
        ></textarea>
      </label>

      <div class="field">
        <span class="lbl">Project Color</span>
        <div class="swatch-row">
          {#each BOT_SWATCHES as sw (sw.id)}
            <button
              type="button"
              class="swatch-btn"
              class:active={color.toLowerCase() === sw.hex.toLowerCase()}
              style:background={sw.hex}
              title={sw.id}
              aria-label="Select color {sw.id}"
              onclick={() => (color = sw.hex)}
            >
              {#if color.toLowerCase() === sw.hex.toLowerCase()}
                <Check size={12} strokeWidth={3} color={sw.textOnAccent} />
              {/if}
            </button>
          {/each}
        </div>
      </div>

      {#if editing}
        <section class="eval-card" aria-label="Workspace eval health summary">
          <div class="eval-head">
            <div class="eval-title">
              <BarChart3 size={14} aria-hidden="true" />
              <span>Workspace Eval</span>
            </div>
            <button
              type="button"
              class="eval-refresh-btn"
              disabled={evalLoading}
              aria-label="Refresh workspace eval summary"
              onclick={() => editing && loadProjectEval(editing.id)}
            >
              <RefreshCw size={12} class={evalLoading ? 'spin' : ''} />
              <span>{evalLoading ? 'Refreshing…' : 'Refresh'}</span>
            </button>
          </div>

          {#if evalError}
            <div class="eval-note" role="status">{evalError}</div>
          {:else if evalLoading && !evalSummary}
            <div class="eval-note" role="status">Loading workspace metrics…</div>
          {:else if evalSummary}
            <div class="eval-grid">
              <div class="eval-stat">
                <span class="eval-stat-val">{evalSummary.total_threads}</span>
                <span class="eval-stat-lbl">Threads</span>
              </div>
              <div class="eval-stat">
                <span class="eval-stat-val">
                  {evalSummary.total_decisions > 0
                    ? `${Math.round(evalSummary.decision_resolution_rate * 100)}%`
                    : '—'}
                </span>
                <span class="eval-stat-lbl">
                  Decisions ({evalSummary.resolved_decisions}/{evalSummary.total_decisions})
                </span>
              </div>
              <div class="eval-stat">
                <span class="eval-stat-val">
                  +{evalSummary.positive_lessons} / -{evalSummary.negative_lessons}
                </span>
                <span class="eval-stat-lbl">
                  Lessons ({evalSummary.active_lessons} active)
                </span>
              </div>
              <div class="eval-stat">
                <span
                  class="eval-stat-val"
                  class:eval-ok={evalSummary.regressions_count === 0}
                  class:eval-warn={evalSummary.regressions_count > 0}
                >
                  {evalSummary.regressions_count}
                </span>
                <span class="eval-stat-lbl">Regressions</span>
              </div>
            </div>
          {/if}
        </section>
      {/if}
    </div>

    <footer class="modal-foot" class:has-delete={Boolean(editing)}>
      {#if editing}
        <button
          type="button"
          class="btn-delete"
          disabled={saving || deleting}
          onclick={handleDelete}
          title="Removes project from Clankers (never deletes files on disk)"
        >
          <Trash2 size={14} />
          <span>{deleting ? 'Removing…' : 'Remove Project'}</span>
        </button>
      {/if}
      <div class="foot-right">
        <button type="button" class="btn-cancel" disabled={saving || deleting} onclick={closeModal}>
          Cancel
        </button>
        <button type="button" class="btn-create" disabled={!canSubmit} onclick={submit}>
          {#if saving}
            {editing ? 'Saving…' : 'Creating…'}
          {:else}
            {editing ? 'Save Project' : 'Create Project'}
          {/if}
        </button>
      </div>
    </footer>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.58);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 360;
    animation: fade-in 0.1s ease-out;
  }

  .modal {
    width: 480px;
    max-width: calc(100vw - 32px);
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 18px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.5);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .modal-head {
    padding: 16px 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .head-left {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .head-ico {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  h3 {
    margin: 0;
    font-size: 15.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .close-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .modal-body {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    max-height: 70vh;
    overflow-y: auto;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .lbl {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .eval-card {
    margin-top: 2px;
    padding: 12px 13px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .eval-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .eval-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .eval-refresh-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11.5px;
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    cursor: pointer;
  }

  .eval-refresh-btn:hover:not(:disabled) {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .eval-refresh-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .eval-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .eval-stat {
    padding: 8px 10px;
    border-radius: 9px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .eval-stat-val {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .eval-stat-val.eval-ok {
    color: #34d399;
  }

  .eval-stat-val.eval-warn {
    color: #f59e0b;
  }

  .eval-stat-lbl {
    font-size: 11px;
    color: var(--text-muted);
  }

  .eval-note {
    font-size: 12px;
    color: var(--text-secondary);
  }

  :global(.spin) {
    animation: eval-spin 1s linear infinite;
  }

  @keyframes eval-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .opt {
    color: var(--text-muted);
    font-weight: 400;
  }

  .input,
  .textarea {
    width: 100%;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 11px;
    padding: 9px 12px;
    font-size: 13.5px;
    color: var(--text-strong);
    outline: none;
    transition: border-color 0.12s ease;
  }

  .input:focus,
  .textarea:focus {
    border-color: var(--accent-color);
  }

  .textarea {
    resize: vertical;
  }

  .dir-row {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .dir-browse-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 36px;
    padding: 0 11px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
  }

  .dir-browse-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .path-hint {
    font-size: 11.5px;
    color: var(--text-muted);
    line-height: 1.4;
  }

  .path-hint code {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .swatch-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    padding: 2px 0;
  }

  .swatch-btn {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 2px solid transparent;
    display: flex;
    align-items: center;
    justify-content: center;
    box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.16);
    transition: transform 0.12s ease, box-shadow 0.12s ease;
  }

  .swatch-btn:hover {
    transform: scale(1.1);
  }

  .swatch-btn.active {
    transform: scale(1.1);
    box-shadow: 0 0 0 2px var(--bg-chat), 0 0 0 4px var(--accent-color);
  }

  .modal-foot {
    padding: 12px 18px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }

  .modal-foot.has-delete {
    justify-content: space-between;
  }

  .foot-right {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .btn-delete {
    height: 36px;
    padding: 0 13px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    background: rgba(240, 77, 88, 0.12);
    border: 1px solid rgba(240, 77, 88, 0.25);
    color: var(--danger);
    font-size: 12.5px;
    font-weight: 500;
  }

  .btn-delete:hover:not(:disabled) {
    background: rgba(240, 77, 88, 0.2);
  }

  .btn-cancel {
    height: 36px;
    padding: 0 16px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 500;
  }

  .btn-cancel:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .btn-create {
    height: 36px;
    padding: 0 18px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 13px;
    font-weight: 600;
  }

  .btn-create:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .btn-create:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
