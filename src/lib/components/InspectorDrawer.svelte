<script lang="ts">
  import { Settings, Search, X, Clock, Play, Plus, Image, FileText, Trash2, Power } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import { resolveAttachmentUrl } from '../api';

  let librarySearchOpen = $state(false);
  let libraryQuery = $state('');
  let showAddRoutine = $state(false);
  let newTitle = $state('');
  let newSchedule = $state('Weekdays around 9:00 AM');
  let newPrompt = $state('');

  const bot = $derived(store.activeBot);
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#a16b39', store.settings.accent));
  const pendingCount = $derived(
    bot && store.computerState?.bot_id === bot.id ? store.computerState.pending_count : 0
  );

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

  async function addRoutine() {
    if (!newTitle.trim() || !newPrompt.trim()) return;
    await store.createRoutine(newTitle.trim(), newSchedule.trim() || 'Daily 9:00 AM', newPrompt.trim());
    newTitle = '';
    newPrompt = '';
    showAddRoutine = false;
  }

  async function toggleComputer() {
    if (!bot) return;
    const next = bot.computer_status === 'awake' ? 'asleep' : 'awake';
    await store.updateBot(bot.id, { computer_status: next });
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
            <input class="sm-input" placeholder="Routine title" bind:value={newTitle} />
            <input class="sm-input" placeholder="Schedule (e.g. Weekdays 9:00 AM)" bind:value={newSchedule} />
            <input class="sm-input" placeholder="Prompt to run..." bind:value={newPrompt} />
            <div class="form-btns">
              <button class="btn-ghost" onclick={() => (showAddRoutine = false)}>Cancel</button>
              <button class="btn-white" onclick={addRoutine}>Save</button>
            </div>
          </div>
        {/if}

        <div class="card-group">
          {#if store.routines.length === 0}
            <div class="empty-card">No routines scheduled yet</div>
          {:else}
            {#each store.routines as r (r.id)}
              <div class="routine-row">
                <div class="routine-icon">
                  <Clock size={15} />
                </div>
                <div class="routine-info">
                  <div class="routine-title">{r.title}</div>
                  <div class="routine-sub">{r.schedule_label}</div>
                </div>
                <div class="routine-actions">
                  <button
                    class="run-mini"
                    title="Run routine now"
                    onclick={() => store.runRoutineNow(r)}
                  >
                    <Play size={11} />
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
            {/each}
          {/if}
        </div>

        <!-- Computer -->
        <div class="section-head"><span>Computer</span></div>
        <div
          class="computer-card"
          role="button"
          tabindex="0"
          onclick={() => (store.computerModalOpen = true)}
          onkeydown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              store.computerModalOpen = true;
            }
          }}
        >
          <div class="comp-info">
            <div class="comp-title-row">
              <span class="comp-title">Bot's computer</span>
              {#if pendingCount > 0}
                <span class="pending-badge">{pendingCount} pending</span>
              {/if}
            </div>
            <div class="comp-sub-row">
              <span class="comp-sub">{bot.computer_status === 'awake' ? 'Active' : 'Asleep'}</span>
              <button
                class="comp-power-btn"
                class:awake={bot.computer_status === 'awake'}
                title={bot.computer_status === 'awake' ? 'Put to sleep' : 'Wake computer'}
                onclick={(e) => {
                  e.stopPropagation();
                  toggleComputer();
                }}
              >
                <Power size={11} />
                <span>{bot.computer_status === 'awake' ? 'Sleep' : 'Wake'}</span>
              </button>
            </div>
          </div>
          <div class="comp-screen" class:awake={bot.computer_status === 'awake'}>
            <BotAvatar
              shape={bot.shape}
              color={bot.color}
              size={28}
              expression={bot.computer_status === 'awake' ? 'neutral' : 'sleeping'}
            />
          </div>
        </div>

        <!-- Voice chat -->
        <div class="section-head"><span>Voice chat</span></div>
        <div class="card-group voice-card">
          <div class="voice-row">
            <span>Voice</span>
            <select
              class="dark-select"
              value={`${bot.voice} ${bot.voice_speed}`}
              onchange={(e) => {
                const [voice, speed] = (e.currentTarget.value || 'Liora 1.0x').split(' ');
                store.updateBot(bot.id, { voice, voice_speed: speed || '1.0x' });
              }}
            >
              <option value="Liora 1.0x">Liora 1.0x</option>
              <option value="Ara 1.0x">Ara 1.0x</option>
              <option value="Rex 1.0x">Rex 1.0x</option>
              <option value="Sal 1.0x">Sal 1.0x</option>
              <option value="Eve 1.2x">Eve 1.2x</option>
            </select>
          </div>
          <div class="voice-row">
            <span>Language</span>
            <select
              class="dark-select"
              value={bot.language}
              onchange={(e) => store.updateBot(bot.id, { language: e.currentTarget.value })}
            >
              <option value="Auto-detect">Auto-detect</option>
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
            class="lib-search"
            placeholder="Filter files..."
            bind:value={libraryQuery}
          />
        {/if}

        <div class="section-head"><span>Private to you</span></div>
        <div class="card-group lib-list">
          {#if filteredPrivate.length === 0}
            <div class="empty-card">No shared files yet</div>
          {:else}
            {#each filteredPrivate as f (f.id)}
              <button
                class="lib-row"
                onclick={() => {
                  if (f.is_image) store.lightboxAttachment = f;
                  else window.open(resolveAttachmentUrl(f.url), '_blank');
                }}
              >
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
              <button
                class="lib-row"
                onclick={() => (store.lightboxAttachment = f)}
              >
                <span class="lib-ico"><Image size={14} /></span>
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
    height: 54px;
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
    background: #1b1b1d;
    border: 1px solid rgba(255, 255, 255, 0.07);
    color: #c8c8ce;
    display: flex;
    align-items: center;
    justify-content: center;
    -webkit-app-region: no-drag;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .insp-circle:hover,
  .insp-circle.active {
    background: #28282b;
    color: #ffffff;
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
    color: #f5f5f5;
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
    color: #e4e4e7;
  }

  .tab-pill.active {
    background: #232326;
    color: #ffffff;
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
    background: rgba(255, 255, 255, 0.08);
    color: #ffffff;
  }

  .card-group {
    background: #18181a;
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 14px;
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
    gap: 10px;
    padding: 12px 12px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.05);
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
  }

  .routine-actions {
    display: flex;
    align-items: center;
    gap: 6px;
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

  .run-mini:hover {
    background: rgba(255, 255, 255, 0.09);
    color: #ffffff;
  }

  .run-mini.del:hover {
    color: #f04d58;
  }

  .toggle-switch {
    width: 36px;
    height: 21px;
    border-radius: 999px;
    background: #323236;
    padding: 2px;
    display: flex;
    align-items: center;
    transition: background 0.16s ease;
  }

  .toggle-knob {
    width: 17px;
    height: 17px;
    border-radius: 50%;
    background: #ffffff;
    transition: transform 0.16s ease;
  }

  .toggle-switch.on .toggle-knob {
    transform: translateX(15px);
  }

  .add-routine-form {
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.09);
    border-radius: 12px;
    padding: 10px;
    margin-bottom: 10px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .sm-input,
  .lib-search {
    width: 100%;
    background: #131315;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 8px;
    padding: 7px 9px;
    font-size: 12.5px;
    color: #ffffff;
    outline: none;
  }

  .lib-search {
    margin-bottom: 8px;
  }

  .form-btns {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 2px;
  }

  .btn-ghost {
    padding: 5px 10px;
    border-radius: 8px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .btn-white {
    padding: 5px 12px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: #f2f2f2;
    color: #111111;
  }

  .computer-card {
    width: 100%;
    background: #18181a;
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 14px;
    padding: 12px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    text-align: left;
    cursor: pointer;
    transition: background 0.12s ease;
  }

  .computer-card:hover {
    background: #1f1f22;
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
    background: rgba(255, 255, 255, 0.07);
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: #d4d4d8;
    font-size: 11px;
    font-weight: 500;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .comp-power-btn:hover {
    background: rgba(255, 255, 255, 0.14);
    color: #ffffff;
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
    background: linear-gradient(135deg, #2b2b2f 0%, #3d3d42 100%);
    border: 1px solid rgba(255, 255, 255, 0.08);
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
    background: #232326;
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 8px;
    padding: 5px 10px;
    font-size: 12.5px;
    color: #e4e4e7;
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
    background: rgba(255, 255, 255, 0.05);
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
    background: #262629;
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
</style>
