<script lang="ts">
  import { FolderOpen, Trash2, X, Check } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';

  const target = $derived(store.repoMappingModalTarget);
  const existing = $derived.by(() => {
    if (!target) return null;
    return (
      store.linearWorkspace?.mappings.find(
        (m) =>
          m.linear_scope_type === target.scopeType &&
          m.linear_scope_id === target.scopeId
      ) ?? null
    );
  });

  let selectedProjectId = $state('');
  let repoPath = $state('');
  let defaultModel = $state<'neon' | 'hydrogen'>('neon');
  let autoSyncStatus = $state(true);
  let saving = $state(false);
  let deleting = $state(false);

  $effect(() => {
    const m = existing;
    selectedProjectId = m?.project_id ?? '';
    repoPath = m?.repo_path ?? '';
    defaultModel = m?.default_model === 'hydrogen' ? 'hydrogen' : 'neon';
    autoSyncStatus = m ? m.auto_sync_status : true;
  });

  function closeModal() {
    if (saving || deleting) return;
    store.repoMappingModalTarget = null;
  }

  function handleProjectSelect(e: Event) {
    const pid = (e.currentTarget as HTMLSelectElement).value;
    selectedProjectId = pid;
    if (pid) {
      const proj = store.projects.find((p) => p.id === pid);
      if (proj) repoPath = proj.path;
    }
  }

  async function pickFolder() {
    if (!window.clankers?.pickDirectory) return;
    try {
      const picked = await window.clankers.pickDirectory();
      if (picked) {
        repoPath = picked;
        const match = store.projects.find(
          (p) => p.path.trim().replace(/\/+$/, '') === picked.trim().replace(/\/+$/, '')
        );
        selectedProjectId = match?.id ?? '';
      }
    } catch {
      // ignore picker errors
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!target || saving) return;
    saving = true;
    try {
      await store.saveLinearRepoMapping({
        linear_scope_type: target.scopeType,
        linear_scope_id: target.scopeId,
        linear_scope_name: target.scopeName,
        project_id: selectedProjectId || null,
        repo_path: repoPath.trim(),
        default_model: defaultModel,
        auto_sync_status: autoSyncStatus
      });
      store.repoMappingModalTarget = null;
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to save repo mapping');
    } finally {
      saving = false;
    }
  }

  async function removeMapping() {
    if (!target || !existing || deleting) return;
    deleting = true;
    try {
      await store.deleteLinearRepoMapping(target.scopeType, target.scopeId);
      store.repoMappingModalTarget = null;
    } catch (err: any) {
      store.showToast(err?.message || 'Failed to remove mapping');
    } finally {
      deleting = false;
    }
  }
</script>

{#if target}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onclick={closeModal}>
    <div
      class="modal-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="repo-map-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="modal-hdr">
        <div>
          <div class="modal-eyebrow">
            Linear {target.scopeType === 'project' ? 'Project' : 'Team'} Configuration
          </div>
          <h2 id="repo-map-title">{target.scopeName}</h2>
        </div>
        <button type="button" class="icon-close" aria-label="Close" onclick={closeModal}>
          <X size={16} />
        </button>
      </div>

      <form class="modal-body" onsubmit={save}>
        <div class="field">
          <label for="lmap-existing-proj">Existing Clankers Project (optional)</label>
          <select id="lmap-existing-proj" value={selectedProjectId} onchange={handleProjectSelect}>
            <option value="">Custom folder path…</option>
            {#each store.projects as proj (proj.id)}
              <option value={proj.id}>{proj.name} ({proj.path})</option>
            {/each}
          </select>
        </div>

        <div class="field">
          <label for="lmap-repo-path">Local Git Repository Path</label>
          <div class="path-row">
            <input
              id="lmap-repo-path"
              class="selectable"
              type="text"
              placeholder="/Users/you/code/my-repo"
              bind:value={repoPath}
            />
            {#if window.clankers?.pickDirectory}
              <button type="button" class="browse-btn" onclick={pickFolder}>
                <FolderOpen size={14} />
                <span>Browse</span>
              </button>
            {/if}
          </div>
        </div>

        <div class="field">
          <label for="lmap-model">Default Model</label>
          <select id="lmap-model" bind:value={defaultModel}>
            <option value="neon">Neon (Coding)</option>
            <option value="hydrogen">Hydrogen (Very easy tasks)</option>
          </select>
        </div>

        <label class="checkbox-row" for="lmap-autosync">
          <input id="lmap-autosync" type="checkbox" bind:checked={autoSyncStatus} />
          <span>Automatically move Linear tickets to <strong>In Progress</strong> when work starts</span>
        </label>

        <div class="modal-ftr">
          {#if existing}
            <button
              type="button"
              class="danger-btn"
              disabled={saving || deleting}
              onclick={removeMapping}
            >
              <Trash2 size={14} />
              <span>Unlink</span>
            </button>
          {:else}
            <span></span>
          {/if}
          <div class="ftr-right">
            <button type="button" class="cancel-btn" onclick={closeModal}>Cancel</button>
            <button type="submit" class="save-btn" disabled={saving || !repoPath.trim()}>
              <Check size={14} />
              <span>{saving ? 'Saving…' : 'Save Link'}</span>
            </button>
          </div>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.56);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 900;
    padding: 20px;
  }

  .modal-card {
    width: 100%;
    max-width: 500px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 14px;
    overflow: hidden;
    box-shadow: 0 24px 48px rgba(0, 0, 0, 0.4);
  }

  .modal-hdr {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    padding: 18px 20px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .modal-eyebrow {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: #8b96f8;
    margin-bottom: 3px;
  }

  h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 650;
    color: var(--text-primary);
  }

  .icon-close {
    background: transparent;
    border: none;
    color: var(--text-muted);
    cursor: pointer;
    padding: 4px;
    border-radius: 6px;
  }

  .icon-close:hover {
    color: var(--text-primary);
    background: rgba(255, 255, 255, 0.06);
  }

  .modal-body {
    padding: 18px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex: 1;
  }

  .field label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .field input,
  .field select {
    height: 36px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 13px;
  }

  .path-row {
    display: flex;
    gap: 8px;
  }

  .path-row input {
    flex: 1;
    min-width: 0;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12.5px;
  }

  .browse-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0 12px;
    height: 36px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .browse-btn:hover {
    border-color: #5e6ad2;
  }

  .checkbox-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .modal-ftr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .ftr-right {
    display: flex;
    gap: 8px;
  }

  .cancel-btn,
  .save-btn,
  .danger-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 13px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid transparent;
  }

  .cancel-btn {
    background: transparent;
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .save-btn {
    background: #5e6ad2;
    color: #ffffff;
  }

  .save-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .danger-btn {
    background: rgba(239, 68, 68, 0.12);
    color: #f87171;
  }
</style>
