<script lang="ts">
  import { Users, X, Check, Trash2, Folder, FolderOpen, Plus } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { BOT_SWATCHES } from '../colors';
  import { store } from '../stores/app.svelte';

  const editing = $derived(store.editingTeam);

  let name = $state(store.editingTeam?.name ?? '');
  let description = $state(store.editingTeam?.description ?? '');
  let color = $state(store.editingTeam?.color ?? '#1884fc');
  let selectedBotIds = $state<string[]>(
    store.editingTeam
      ? store.editingTeam.members.map((m) => m.bot_id)
      : store.chiefOfStaffBot
        ? [store.chiefOfStaffBot.id]
        : []
  );
  let selectedProjectIds = $state<string[]>(
    store.editingTeam ? (store.editingTeam.projects ?? []).map((p) => p.id) : []
  );
  let autoCreateWorkspace = $state(!store.editingTeam);
  let workspacePath = $state('');
  let saving = $state(false);
  let deleting = $state(false);

  const teamSlugPreview = $derived.by(() => {
    const s = name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 48);
    return s || 'new-team';
  });

  const canSubmit = $derived(Boolean(name.trim() && !saving && !deleting));

  function closeModal() {
    if (saving || deleting) return;
    store.teamModalOpen = false;
    store.editingTeam = null;
  }

  function toggleBot(id: string) {
    if (selectedBotIds.includes(id)) {
      selectedBotIds = selectedBotIds.filter((x) => x !== id);
    } else {
      selectedBotIds = [...selectedBotIds, id];
    }
  }

  function toggleProject(id: string) {
    if (selectedProjectIds.includes(id)) {
      selectedProjectIds = selectedProjectIds.filter((x) => x !== id);
    } else {
      selectedProjectIds = [...selectedProjectIds, id];
    }
  }

  async function pickWorkspaceDir() {
    if (!window.clankers?.pickDirectory) return;
    try {
      const picked = await window.clankers.pickDirectory();
      if (picked) {
        workspacePath = picked;
        autoCreateWorkspace = true;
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
        await store.updateTeam(editing.id, {
          name: trimmedName,
          description: description.trim(),
          color,
          bot_ids: selectedBotIds,
          project_ids: selectedProjectIds
        });
      } else {
        await store.createTeam({
          name: trimmedName,
          description: description.trim(),
          color,
          bot_ids: selectedBotIds,
          project_ids: selectedProjectIds,
          workspace_path: workspacePath.trim() || null,
          auto_create_workspace: selectedProjectIds.length === 0 && autoCreateWorkspace
        });
      }
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save team');
    } finally {
      saving = false;
    }
  }

  async function handleDelete() {
    if (!editing || saving || deleting) return;
    deleting = true;
    try {
      await store.deleteTeam(editing.id);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to delete team');
    } finally {
      deleting = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && !store.projectModalOpen) {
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
          <Users size={16} />
        </span>
        <h3>{editing ? 'Edit Team' : 'New Team'}</h3>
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
        <span class="lbl">Team Name</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input
          class="input selectable"
          autofocus
          placeholder="e.g. Product Team, Growth, Security"
          bind:value={name}
          onkeydown={(e) => {
            if (e.key === 'Enter' && canSubmit) submit();
          }}
        />
      </label>

      <label class="field">
        <span class="lbl">Description <span class="opt">(optional)</span></span>
        <textarea
          class="textarea selectable"
          rows="2"
          placeholder="What does this team focus on?"
          bind:value={description}
        ></textarea>
      </label>

      <div class="field">
        <span class="lbl">Team Color</span>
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

      <div class="field">
        <div class="sub-hdr">
          <span class="lbl">Projects ({selectedProjectIds.length} selected)</span>
          <button
            type="button"
            class="new-link"
            onclick={() => store.openCreateProject()}
          >
            <Plus size={12} />
            <span>New project</span>
          </button>
        </div>
        {#if store.projects.length > 0}
          <div class="bot-pills">
            {#each store.projects as proj (proj.id)}
              {@const active = selectedProjectIds.includes(proj.id)}
              <button
                type="button"
                class="bot-pill"
                class:active
                title={proj.path}
                onclick={() => toggleProject(proj.id)}
              >
                <span class="proj-ico" style:color={proj.color}><Folder size={14} /></span>
                <span class="pill-name">{proj.name}</span>
                {#if active}
                  <span class="pill-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </button>
            {/each}
          </div>
        {:else}
          <div class="empty-note">No projects yet. Create one or auto-create a team workspace below.</div>
        {/if}

        {#if !editing && selectedProjectIds.length === 0}
          <div class="ws-box">
            <label class="ws-check-row">
              <input type="checkbox" bind:checked={autoCreateWorkspace} />
              <span>Auto-create workspace project for this team</span>
            </label>
            {#if autoCreateWorkspace}
              <div class="dir-row">
                <input
                  class="input selectable"
                  placeholder="~/Clankers/workspaces/{teamSlugPreview}"
                  bind:value={workspacePath}
                />
                {#if typeof window !== 'undefined' && window.clankers?.pickDirectory}
                  <button
                    type="button"
                    class="dir-browse-btn"
                    onclick={pickWorkspaceDir}
                    title="Pick an existing repo or folder"
                  >
                    <FolderOpen size={14} />
                    <span>Browse</span>
                  </button>
                {/if}
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <div class="field">
        <span class="lbl">Member Bots ({selectedBotIds.length} selected)</span>
        {#if store.bots.length === 0}
          <div class="empty-note">No bots available yet.</div>
        {:else}
          <div class="bot-pills">
            {#each store.bots as bot (bot.id)}
              {@const active = selectedBotIds.includes(bot.id)}
              <button
                type="button"
                class="bot-pill"
                class:active
                onclick={() => toggleBot(bot.id)}
              >
                <BotAvatar shape={bot.shape} color={bot.color} size={20} />
                <span class="pill-name">{bot.name}</span>
                {#if bot.role === 'chief_of_staff'}
                  <span class="pill-tag">Orchestrator</span>
                {/if}
                {#if active}
                  <span class="pill-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </button>
            {/each}
          </div>
        {/if}
      </div>
    </div>

    <footer class="modal-foot" class:has-delete={Boolean(editing)}>
      {#if editing}
        <button
          type="button"
          class="btn-delete"
          disabled={saving || deleting}
          onclick={handleDelete}
        >
          <Trash2 size={14} />
          <span>{deleting ? 'Deleting…' : 'Delete Team'}</span>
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
            {editing ? 'Save Team' : 'Create Team'}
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
    z-index: 340;
    animation: fade-in 0.1s ease-out;
  }

  .modal {
    width: 490px;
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

  .empty-note {
    font-size: 12.5px;
    color: var(--text-muted);
    padding: 4px 0;
  }

  .bot-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  .bot-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 10px 6px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .bot-pill:hover {
    background: var(--bg-surface-hover);
  }

  .bot-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-strong);
  }

  .pill-name {
    font-weight: 500;
  }

  .pill-tag {
    font-size: 10.5px;
    color: var(--text-secondary);
    background: var(--bg-surface-hover);
    padding: 1px 6px;
    border-radius: 999px;
  }

  .pill-check {
    color: var(--accent-color);
    display: flex;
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
    transition: background 0.12s ease;
  }

  .btn-delete:hover:not(:disabled) {
    background: rgba(240, 77, 88, 0.2);
  }

  .btn-delete:disabled {
    opacity: 0.45;
    cursor: default;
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
    transition: filter 0.12s ease;
  }

  .btn-create:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .btn-create:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .sub-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .new-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--accent-color);
    padding: 2px 7px;
    border-radius: 999px;
  }

  .new-link:hover {
    background: var(--accent-soft);
  }

  .proj-ico {
    display: inline-flex;
    align-items: center;
  }

  .ws-box {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
    padding: 10px 12px;
    border-radius: 11px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .ws-check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
    cursor: pointer;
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
    background: var(--bg-chat);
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
</style>
