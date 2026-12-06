<script lang="ts">
  import {
    Settings,
    Search,
    X,
    Clock,
    Play,
    Plus,
    FileText,
    Trash2,
    Power,
    Pencil,
    RefreshCw,
    Globe
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { api, resolveAttachmentUrl } from '../api';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import type { Attachment, Routine } from '../types';

  let librarySearchOpen = $state(false);
  let libraryQuery = $state('');

  let showAddRoutine = $state(false);
  let newTitle = $state('');
  let newSchedule = $state('Weekdays around 9:00 AM');
  let newIntervalMinutes = $state<number>(0);
  let newPrompt = $state('');
  let savingRoutine = $state(false);

  let editingRoutineId = $state<string | null>(null);
  let editTitle = $state('');
  let editSchedule = $state('');
  let editIntervalMinutes = $state<number>(0);
  let editPrompt = $state('');
  let savingRoutineEdit = $state(false);

  let runningRoutineId = $state<string | null>(null);
  let togglingComputer = $state(false);

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent));
  const pendingCount = $derived(
    bot && store.computerState?.bot_id === bot.id ? store.computerState.pending_count : 0
  );

  const canSaveNewRoutine = $derived(
    newTitle.trim().length > 0 && newPrompt.trim().length > 0
  );
  const canSaveEditRoutine = $derived(
    editTitle.trim().length > 0 && editPrompt.trim().length > 0
  );

  const voiceOptions = ['Liora', 'Ara', 'Rex', 'Sal', 'Eve'];
  const speedOptions = ['0.8x', '0.9x', '1.0x', '1.1x', '1.2x', '1.5x'];

  let lastBotId = $state<string | null>(null);
  $effect(() => {
    const id = bot?.id ?? null;
    if (id !== lastBotId) {
      lastBotId = id;
      libraryQuery = '';
      librarySearchOpen = false;
      showAddRoutine = false;
      editingRoutineId = null;
    }
  });

  const filteredArtifacts = $derived.by(() => {
    const q = libraryQuery.trim().toLowerCase();
    if (!q) return store.artifacts;
    return store.artifacts.filter(
      (a) =>
        a.title.toLowerCase().includes(q) ||
        (a.url || '').toLowerCase().includes(q) ||
        a.kind.toLowerCase().includes(q)
    );
  });

  const filteredPrivate = $derived.by(() => {
    const q = libraryQuery.trim().toLowerCase();
    if (!q) return store.library.private_files;
    return store.library.private_files.filter((f) =>
      f.original_name.toLowerCase().includes(q)
    );
  });

  const filteredBotFiles = $derived.by(() => {
    const q = libraryQuery.trim().toLowerCase();
    if (!q) return store.library.bot_files;
    return store.library.bot_files.filter((f) =>
      f.original_name.toLowerCase().includes(q)
    );
  });

  function openAttachment(f: Attachment) {
    if (f.is_image) {
      store.lightboxAttachment = f;
    } else {
      store.openAttachmentInViewer(f);
    }
  }

  async function addRoutine() {
    if (!bot || !canSaveNewRoutine || savingRoutine) return;
    savingRoutine = true;
    try {
      const interval = Math.max(0, Math.floor(Number(newIntervalMinutes) || 0));
      const created = await api.createRoutine(bot.id, {
        title: newTitle.trim(),
        schedule_label: newSchedule.trim() || (interval > 0 ? `Every ${interval}m` : 'Manual'),
        prompt: newPrompt.trim(),
        interval_minutes: interval
      });
      if (store.activeBotId === bot.id) {
        store.routines = [created, ...store.routines];
      }
      newTitle = '';
      newSchedule = 'Weekdays around 9:00 AM';
      newIntervalMinutes = 0;
      newPrompt = '';
      showAddRoutine = false;
      store.showToast('Routine saved');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create routine');
    } finally {
      savingRoutine = false;
    }
  }

  function startEditRoutine(r: Routine) {
    editingRoutineId = r.id;
    editTitle = r.title;
    editSchedule = r.schedule_label;
    editIntervalMinutes = r.interval_minutes ?? 0;
    editPrompt = r.prompt;
  }

  async function saveEditRoutine() {
    if (!editingRoutineId || !canSaveEditRoutine || savingRoutineEdit) return;
    savingRoutineEdit = true;
    try {
      const interval = Math.max(0, Math.floor(Number(editIntervalMinutes) || 0));
      const updated = await api.updateRoutine(editingRoutineId, {
        title: editTitle.trim(),
        schedule_label: editSchedule.trim() || (interval > 0 ? `Every ${interval}m` : 'Manual'),
        prompt: editPrompt.trim(),
        interval_minutes: interval
      });
      store.routines = store.routines.map((x) => (x.id === updated.id ? updated : x));
      editingRoutineId = null;
      store.showToast('Routine updated');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to update routine');
    } finally {
      savingRoutineEdit = false;
    }
  }

  async function handleRunRoutine(r: Routine) {
    if (runningRoutineId) return;
    runningRoutineId = r.id;
    try {
      await store.runRoutineNow(r);
    } catch (e: any) {
      store.showToast(e?.message || `Failed to run "${r.title}"`);
    } finally {
      runningRoutineId = null;
    }
  }

  async function toggleComputer() {
    if (!bot || togglingComputer) return;
    togglingComputer = true;
    try {
      const next = bot.computer_status === 'awake' ? 'sleeping' : 'awake';
      await store.setComputerStatus(bot.id, next);
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to toggle computer');
    } finally {
      togglingComputer = false;
    }
  }
</script>

{#if bot}
  <aside class="inspector">
    <div class="insp-header">
      <div class="insp-left-btns">
        <button
          class="insp-circle"
          title="Bot settings"
          onclick={() => {
            store.botSettingsTab = 'general';
            store.botSettingsOpen = true;
          }}
        >
          <Settings size={15} />
        </button>

        {#if store.inspectorTab === 'library'}
          <button
            class="insp-circle"
            class:active={librarySearchOpen}
            title="Search library"
            onclick={() => {
              librarySearchOpen = !librarySearchOpen;
              if (!librarySearchOpen) libraryQuery = '';
            }}
          >
            <Search size={15} />
          </button>
        {/if}
      </div>

      <button
        class="insp-circle"
        title="Close"
        onclick={() => (store.inspectorOpen = false)}
      >
        <X size={15} />
      </button>
    </div>

    <div class="insp-body">
      <div class="hero">
        <BotAvatar shape={bot.shape} color={bot.color} size={78} />
        <div class="hero-name">{bot.name}</div>

        <div class="tab-bar">
          <button
            class="tab-pill"
            class:active={store.inspectorTab === 'activity'}
            onclick={() => (store.inspectorTab = 'activity')}
          >
            Activity
          </button>
          <button
            class="tab-pill"
            class:active={store.inspectorTab === 'library'}
            onclick={() => (store.inspectorTab = 'library')}
          >
            Library
          </button>
        </div>
      </div>

      {#if store.inspectorTab === 'activity'}
        <!-- Routines -->
        <div class="section-head">
          <span>Routines</span>
          <button
            class="mini-add"
            onclick={() => (showAddRoutine = !showAddRoutine)}
            title="Add routine"
          >
            <Plus size={13} />
          </button>
        </div>

        {#if showAddRoutine}
          <div class="add-routine-form">
            <input class="sm-input selectable" placeholder="Routine title *" bind:value={newTitle} />
            <input
              class="sm-input selectable"
              placeholder="Schedule label (e.g. Weekdays 9:00 AM)"
              bind:value={newSchedule}
            />
            <label class="interval-row">
              <span>Interval (minutes, 0 = manual)</span>
              <input
                class="sm-input interval-in selectable"
                type="number"
                min="0"
                step="5"
                bind:value={newIntervalMinutes}
              />
            </label>
            <textarea
              class="sm-input sm-ta selectable"
              rows="2"
              placeholder="Prompt to run... *"
              bind:value={newPrompt}
            ></textarea>
            <div class="form-btns">
              <button class="btn-ghost" onclick={() => (showAddRoutine = false)}>Cancel</button>
              <button
                class="btn-white"
                disabled={!canSaveNewRoutine || savingRoutine}
                onclick={addRoutine}
              >
                {savingRoutine ? 'Saving...' : 'Save'}
              </button>
            </div>
          </div>
        {/if}

        <div class="card-group">
          {#if store.routines.length === 0}
            <div class="empty-card">No routines scheduled yet</div>
          {:else}
            {#each store.routines as r (r.id)}
              {#if editingRoutineId === r.id}
                <div class="edit-routine-form">
                  <input class="sm-input selectable" placeholder="Routine title *" bind:value={editTitle} />
                  <input
                    class="sm-input selectable"
                    placeholder="Schedule label"
                    bind:value={editSchedule}
                  />
                  <label class="interval-row">
                    <span>Interval (min, 0 = manual)</span>
                    <input
                      class="sm-input interval-in selectable"
                      type="number"
                      min="0"
                      step="5"
                      bind:value={editIntervalMinutes}
                    />
                  </label>
                  <textarea
                    class="sm-input sm-ta selectable"
                    rows="2"
                    placeholder="Prompt to run... *"
                    bind:value={editPrompt}
                  ></textarea>
                  <div class="form-btns">
                    <button class="btn-ghost" onclick={() => (editingRoutineId = null)}>Cancel</button>
                    <button
                      class="btn-white"
                      disabled={!canSaveEditRoutine || savingRoutineEdit}
                      onclick={saveEditRoutine}
                    >
                      {savingRoutineEdit ? 'Saving...' : 'Save'}
                    </button>
                  </div>
                </div>
              {:else}
                <div class="routine-row">
                  <div class="routine-icon">
                    <Clock size={15} />
                  </div>
                  <div class="routine-info">
                    <div class="routine-title">{r.title}</div>
                    <div class="routine-sub">
                      {r.schedule_label}{#if r.interval_minutes > 0} · {r.interval_minutes}m{/if}
                    </div>
                  </div>
                  <div class="routine-actions">
                    <button
                      class="run-mini"
                      title="Run routine now"
                      disabled={runningRoutineId !== null}
                      onclick={() => handleRunRoutine(r)}
                    >
                      {#if runningRoutineId === r.id}
                        <RefreshCw size={11} class="spin" />
                      {:else}
                        <Play size={11} />
                      {/if}
                    </button>
                    <button
                      class="run-mini"
                      title="Edit routine"
                      onclick={() => startEditRoutine(r)}
                    >
                      <Pencil size={11} />
                    </button>
                    <button
                      class="toggle-switch"
                      class:on={r.enabled}
                      style:background={r.enabled ? swatch.btnBg : undefined}
                      onclick={() => store.toggleRoutine(r)}
                      aria-label="Toggle routine"
                    >
                      <span class="toggle-knob"></span>
                    </button>
                    <button
                      class="run-mini del"
                      title="Delete routine"
                      onclick={() => store.deleteRoutine(r.id)}
                    >
                      <Trash2 size={11} />
                    </button>
                  </div>
                </div>
              {/if}
            {/each}
          {/if}
        </div>

        <!-- Computer -->
        <div class="section-head"><span>Computer</span></div>
        <div class="computer-card">
          <div class="comp-info">
            <button
              type="button"
              class="comp-open-btn"
              onclick={() => (store.computerModalOpen = true)}
            >
              <div class="comp-title-row">
                <span class="comp-title">Bot's computer</span>
                {#if pendingCount > 0}
                  <span class="pending-badge">{pendingCount} pending</span>
                {/if}
              </div>
            </button>
            <div class="comp-sub-row">
              <span class="comp-sub">{bot.computer_status === 'awake' ? 'Active' : 'Asleep'}</span>
              <button
                type="button"
                class="comp-power-btn"
                class:awake={bot.computer_status === 'awake'}
                disabled={togglingComputer}
                title={bot.computer_status === 'awake' ? 'Put to sleep' : 'Wake computer'}
                onclick={toggleComputer}
              >
                <Power size={11} />
                <span>{bot.computer_status === 'awake' ? 'Sleep' : 'Wake'}</span>
              </button>
            </div>
          </div>
          <button
            type="button"
            class="comp-screen"
            class:awake={bot.computer_status === 'awake'}
            title="Open Bot's computer"
            aria-label="Open Bot's computer"
            onclick={() => (store.computerModalOpen = true)}
          >
            <BotAvatar
              shape={bot.shape}
              color={bot.color}
              size={28}
              expression={bot.computer_status === 'awake' ? 'neutral' : 'sleeping'}
            />
          </button>
        </div>

        <!-- Voice chat -->
        <div class="section-head"><span>Voice chat</span></div>
        <div class="card-group voice-card">
          <div class="voice-row">
            <span>Voice</span>
            <select
              class="dark-select"
              value={bot.voice || 'Liora'}
              onchange={(e) => store.updateBot(bot.id, { voice: e.currentTarget.value })}
            >
              {#each voiceOptions as v (v)}
                <option value={v}>{v}</option>
              {/each}
            </select>
          </div>
          <div class="voice-row">
            <span>Speed</span>
            <select
              class="dark-select"
              value={bot.voice_speed || '1.0x'}
              onchange={(e) => store.updateBot(bot.id, { voice_speed: e.currentTarget.value })}
            >
              {#each speedOptions as sp (sp)}
                <option value={sp}>{sp}</option>
              {/each}
            </select>
          </div>
          <div class="voice-row">
            <span>Language</span>
            <select
              class="dark-select"
              value={bot.language || 'Auto-detect'}
              onchange={(e) => store.updateBot(bot.id, { language: e.currentTarget.value })}
            >
              <option value="Auto-detect">Auto-detect (Follow system)</option>
              <option value="English">English</option>
              <option value="Spanish">Spanish</option>
              <option value="French">French</option>
              <option value="Japanese">Japanese</option>
            </select>
          </div>
        </div>
      {:else}
        <!-- Library Tab -->
        {#if librarySearchOpen}
          <input
            class="lib-search selectable"
            placeholder="Filter files..."
            bind:value={libraryQuery}
          />
        {/if}

        <div class="section-head">
          <span>Artifacts &amp; Viewer</span>
          <button
            type="button"
            class="lib-open-viewer"
            onclick={() => {
              store.viewerLauncherOpen = true;
              store.viewerOpen = true;
            }}
          >
            Open Viewer
          </button>
        </div>
        <div class="card-group lib-list">
          {#if filteredArtifacts.length === 0}
            <div class="empty-card">
              {libraryQuery.trim() ? 'No matching artifacts' : 'No artifacts yet'}
            </div>
          {:else}
            {#each filteredArtifacts as art (art.id)}
              <button class="lib-row" onclick={() => store.openArtifactInViewer(art)}>
                <span class="lib-ico">
                  {#if art.kind === 'website'}
                    <Globe size={14} />
                  {:else}
                    <FileText size={14} />
                  {/if}
                </span>
                <span class="lib-name">{art.title}</span>
              </button>
            {/each}
          {/if}
        </div>

        <div class="section-head"><span>Private to you</span></div>
        <div class="card-group lib-list">
          {#if filteredPrivate.length === 0}
            <div class="empty-card">No shared files yet</div>
          {:else}
            {#each filteredPrivate as f (f.id)}
              <button class="lib-row" onclick={() => openAttachment(f)}>
                {#if f.is_image}
                  <img class="lib-thumb" src={resolveAttachmentUrl(f.url)} alt={f.original_name} />
                {:else}
                  <span class="lib-ico"><FileText size={14} /></span>
                {/if}
                <span class="lib-name">{f.original_name}</span>
              </button>
            {/each}
          {/if}
        </div>

        <div class="section-head"><span>Bot's files</span></div>
        <div class="card-group lib-list">
          {#if filteredBotFiles.length === 0}
            <div class="empty-card">No files yet</div>
          {:else}
            {#each filteredBotFiles as f (f.id)}
              <button class="lib-row" onclick={() => openAttachment(f)}>
                {#if f.is_image}
                  <img class="lib-thumb" src={resolveAttachmentUrl(f.url)} alt={f.original_name} />
                {:else}
                  <span class="lib-ico"><FileText size={14} /></span>
                {/if}
                <span class="lib-name">{f.original_name}</span>
              </button>
            {/each}
          {/if}
        </div>
      {/if}
    </div>
  </aside>
{/if}

<style>
  .inspector {
    width: 312px;
    min-width: 312px;
    height: 100%;
    background: var(--bg-chat);
    border-left: 1px solid var(--border-sidebar);
    display: flex;
    flex-direction: column;
    z-index: 16;
  }

  .insp-header {
    height: 56px;
    padding: 0 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    -webkit-app-region: drag;
    flex-shrink: 0;
  }

  .insp-left-btns {
    display: flex;
    align-items: center;
    gap: 8px;
    -webkit-app-region: no-drag;
  }

  .insp-circle {
    width: 34px;
    height: 34px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    -webkit-app-region: no-drag;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .insp-circle:hover,
  .insp-circle.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .insp-body {
    flex: 1;
    overflow-y: auto;
    padding: 6px 16px 20px;
  }

  .hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    margin-bottom: 22px;
  }

  .hero-name {
    font-size: 17px;
    font-weight: 600;
    color: var(--text-strong);
    text-align: center;
  }

  .tab-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
  }

  .tab-pill {
    padding: 5px 13px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .tab-pill:hover {
    color: var(--text-strong);
  }

  .tab-pill.active {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12.5px;
    color: var(--text-secondary);
    margin: 16px 2px 8px;
  }

  .mini-add {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .mini-add:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .card-group {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 16px;
    overflow: hidden;
  }

  .empty-card {
    padding: 15px 14px;
    font-size: 13px;
    color: var(--text-muted);
  }

  .routine-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 12px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .routine-row:last-child {
    border-bottom: none;
  }

  .routine-icon {
    color: var(--text-secondary);
    display: flex;
    flex-shrink: 0;
  }

  .routine-info {
    flex: 1;
    min-width: 0;
  }

  .routine-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .routine-sub {
    font-size: 11.5px;
    color: var(--text-secondary);
    margin-top: 1px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .routine-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .run-mini {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .run-mini:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .run-mini:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .run-mini.del:hover:not(:disabled) {
    color: #f04d58;
  }

  .toggle-switch {
    width: 34px;
    height: 20px;
    border-radius: 999px;
    background: var(--bg-surface-active);
    padding: 2px;
    display: flex;
    align-items: center;
    transition: background 0.16s ease;
  }

  .toggle-knob {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform 0.16s ease;
  }

  .toggle-switch.on .toggle-knob {
    transform: translateX(14px);
  }

  .add-routine-form,
  .edit-routine-form {
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 16px;
    padding: 12px;
    margin-bottom: 10px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .edit-routine-form {
    border: none;
    border-radius: 0;
    margin-bottom: 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .interval-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .interval-in {
    width: 78px !important;
    text-align: right;
  }

  .sm-input,
  .lib-search {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 8px;
    padding: 7px 9px;
    font-size: 12.5px;
    color: var(--text-strong);
    outline: none;
  }

  .sm-ta {
    resize: vertical;
  }

  .lib-search {
    margin-bottom: 8px;
    border-radius: 999px;
    padding: 7px 13px;
  }

  .form-btns {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 2px;
  }

  .btn-ghost {
    padding: 5px 12px;
    border-radius: 999px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .btn-ghost:hover {
    color: var(--text-strong);
  }

  .btn-white {
    padding: 5px 14px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    background: var(--text-strong);
    color: var(--bg-chat);
  }

  .btn-white:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .computer-card {
    width: 100%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: 16px;
    padding: 12px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    text-align: left;
    transition: background 0.12s ease;
  }

  .computer-card:hover {
    background: var(--bg-surface-hover);
  }

  .comp-open-btn {
    width: 100%;
    text-align: left;
    padding: 0;
    color: inherit;
    cursor: pointer;
  }

  .comp-info {
    min-width: 0;
    flex: 1;
  }

  .comp-title-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .comp-title {
    font-size: 13.5px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .pending-badge {
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(245, 158, 11, 0.18);
    border: 1px solid rgba(245, 158, 11, 0.35);
    color: #fbbf24;
    font-size: 10.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .comp-sub-row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 4px;
  }

  .comp-sub {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .comp-power-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .comp-power-btn:hover:not(:disabled) {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .comp-power-btn.awake {
    background: rgba(20, 195, 112, 0.14);
    border-color: rgba(20, 195, 112, 0.3);
    color: #3be08d;
  }

  .comp-screen {
    width: 64px;
    height: 40px;
    border-radius: 9px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .comp-screen.awake {
    background: linear-gradient(135deg, #1b2838 0%, #273e57 100%);
  }

  .voice-card {
    padding: 4px 14px;
  }

  .voice-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 0;
    font-size: 13.5px;
    color: var(--text-primary);
  }

  .dark-select {
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 8px;
    padding: 5px 10px;
    font-size: 12.5px;
    color: var(--text-strong);
    outline: none;
    cursor: pointer;
  }

  .lib-list {
    padding: 4px 0;
  }

  .lib-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    text-align: left;
    transition: background 0.12s ease;
  }

  .lib-row:hover {
    background: var(--bg-surface-hover);
  }

  .lib-thumb {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .lib-ico {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .lib-name {
    font-size: 13px;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .lib-open-viewer {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-color);
    padding: 2px 6px;
    border-radius: 6px;
  }

  .lib-open-viewer:hover {
    background: var(--accent-soft);
  }

  :global(.spin) {
    animation: insp-spin 0.9s linear infinite;
  }

  @keyframes insp-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
