<script lang="ts">
  import { Hash, X, Check, Plus, FolderOpen, Zap, Cpu } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { Team } from '../types';

  let title = $state('');
  let topic = $state('');
  let initialMessage = $state('');
  let executionMode = $state<'orchestrated' | 'acp_swarm'>('orchestrated');
  let acpWorkingDir = $state('');
  let creating = $state(false);

  // Pre-select preset team, or Product Team if present, or Chief of Staff + core specialists
  function defaultParticipants(): string[] {
    const validBotIds = new Set(store.bots.map((b) => b.id));

    if (store.createThreadPresetTeamId) {
      const preset = store.teams.find((t) => t.id === store.createThreadPresetTeamId);
      if (preset) {
        const presetIds = preset.members
          .map((m) => m.bot_id)
          .filter((id) => validBotIds.has(id));
        if (presetIds.length > 0) return presetIds;
      }
    }

    const productTeam = store.teams.find(
      (t) => t.id === 'team-product' || t.name.toLowerCase() === 'product team'
    );
    if (productTeam) {
      const teamIds = productTeam.members
        .map((m) => m.bot_id)
        .filter((id) => validBotIds.has(id));
      if (teamIds.length > 0) return teamIds;
    }

    const ids: string[] = [];
    for (const b of store.bots) {
      if (
        b.role === 'chief_of_staff' ||
        b.provider === 'claude_code' ||
        b.provider === 'antigravity'
      ) {
        ids.push(b.id);
      }
    }
    if (ids.length === 0 && store.bots[0]) {
      ids.push(store.bots[0].id);
    }
    return ids;
  }

  let selectedIds = $state<string[]>(defaultParticipants());

  function isTeamSelected(team: Team): boolean {
    if (team.members.length === 0) return false;
    return team.members.every((m) => selectedIds.includes(m.bot_id));
  }

  const activeTeamIds = $derived(
    store.teams.filter((t) => isTeamSelected(t)).map((t) => t.id)
  );

  const slugPreview = $derived.by(() => {
    const s = title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-+|-+$/g, '')
      .slice(0, 48);
    return s || 'new-thread';
  });

  const canSubmit = $derived(
    Boolean(title.trim() && selectedIds.length >= 1 && store.bots.length > 0 && !creating)
  );

  function closeModal() {
    if (creating) return;
    store.createThreadOpen = false;
    store.createThreadPresetTeamId = null;
  }

  function toggleTeam(team: Team) {
    const memberIds = team.members.map((m) => m.bot_id);
    if (memberIds.length === 0) return;
    if (isTeamSelected(team)) {
      const toRemove = new Set(memberIds);
      selectedIds = selectedIds.filter((id) => !toRemove.has(id));
    } else {
      const next = new Set(selectedIds);
      for (const id of memberIds) next.add(id);
      selectedIds = Array.from(next);
    }
  }

  function toggleBot(id: string) {
    if (selectedIds.includes(id)) {
      selectedIds = selectedIds.filter((x) => x !== id);
    } else {
      selectedIds = [...selectedIds, id];
    }
  }

  async function pickWorkspaceDir() {
    if (!window.clankers?.pickDirectory) return;
    try {
      const picked = await window.clankers.pickDirectory();
      if (picked) acpWorkingDir = picked;
    } catch {
      // ignore picker errors
    }
  }

  async function submit() {
    const trimmedTitle = title.trim();
    if (!trimmedTitle || selectedIds.length === 0 || creating) return;
    creating = true;
    try {
      await store.createThread({
        title: trimmedTitle,
        slug: slugPreview,
        topic: topic.trim(),
        participant_ids: selectedIds,
        team_ids: activeTeamIds,
        created_by_bot_id: store.chiefOfStaffBot?.id ?? null,
        initial_message: initialMessage.trim() || undefined,
        execution_mode: executionMode,
        acp_working_dir:
          executionMode === 'acp_swarm' ? acpWorkingDir.trim() || undefined : undefined
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create thread');
    } finally {
      creating = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && !store.teamModalOpen) {
      e.preventDefault();
      closeModal();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" onclick={closeModal}>
  <div class="modal" role="dialog" aria-modal="true" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <header class="modal-head">
      <div class="head-left">
        <span class="head-ico"><Hash size={16} /></span>
        <h3>New Thread</h3>
      </div>
      <button
        class="close-btn"
        disabled={creating}
        onclick={closeModal}
        aria-label="Close"
      >
        <X size={16} />
      </button>
    </header>

    {#if store.bots.length === 0}
      <div class="empty-body">
        <p>You don't have any Bots yet. Create at least one Bot before starting a multi-bot Thread.</p>
      </div>
      <footer class="modal-foot">
        <button class="btn-cancel" onclick={closeModal}>Cancel</button>
        <button
          class="btn-create"
          onclick={() => {
            store.createThreadOpen = false;
            store.createBotOpen = true;
          }}
        >
          Create a Bot
        </button>
      </footer>
    {:else}
      <div class="modal-body">
        <label class="field">
          <span class="lbl">Title</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input selectable"
            autofocus
            placeholder="e.g. Launch Readiness, API Refactor"
            bind:value={title}
            onkeydown={(e) => {
              if (e.key === 'Enter' && canSubmit) submit();
            }}
          />
          <span class="slug-hint">Channel: <strong>#{slugPreview}</strong></span>
        </label>

        <label class="field">
          <span class="lbl">Topic / Goal</span>
          <textarea
            class="textarea selectable"
            rows="2"
            placeholder="What should the bots collaborate on?"
            bind:value={topic}
          ></textarea>
        </label>

        <div class="field">
          <span class="lbl">Execution Engine</span>
          <div class="engine-grid" role="radiogroup" aria-label="Execution Engine">
            <button
              type="button"
              role="radio"
              aria-checked={executionMode === 'orchestrated'}
              class="engine-card"
              class:active={executionMode === 'orchestrated'}
              onclick={() => (executionMode = 'orchestrated')}
            >
              <div class="engine-card-head">
                <span class="engine-ico"><Cpu size={14} /></span>
                <span class="engine-title">Orchestrated (Claude / API)</span>
                {#if executionMode === 'orchestrated'}
                  <span class="engine-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </div>
              <span class="engine-desc">
                Full Clankers control across Claude Code, API keys &amp; Ollama
              </span>
            </button>

            <button
              type="button"
              role="radio"
              aria-checked={executionMode === 'acp_swarm'}
              class="engine-card"
              class:active={executionMode === 'acp_swarm'}
              onclick={() => (executionMode = 'acp_swarm')}
            >
              <div class="engine-card-head">
                <span class="engine-ico swarm"><Zap size={14} /></span>
                <span class="engine-title">Antigravity Swarm (ACP)</span>
                {#if executionMode === 'acp_swarm'}
                  <span class="engine-check"><Check size={12} strokeWidth={2.6} /></span>
                {/if}
              </div>
              <span class="engine-desc">
                Native /swarm over stateful agy acp (1× subscription rate, skills-based roles)
              </span>
            </button>
          </div>
        </div>

        {#if executionMode === 'acp_swarm'}
          <label class="field">
            <span class="lbl">Workspace Directory <span class="opt">(optional)</span></span>
            <div class="dir-input-row">
              <input
                class="input selectable"
                placeholder="e.g. /path/to/repo (defaults to server workspace)"
                bind:value={acpWorkingDir}
              />
              {#if typeof window !== 'undefined' && window.clankers?.pickDirectory}
                <button
                  type="button"
                  class="dir-browse-btn"
                  onclick={pickWorkspaceDir}
                  title="Choose workspace directory"
                >
                  <FolderOpen size={14} />
                  <span>Browse</span>
                </button>
              {/if}
            </div>
          </label>
        {/if}

        <div class="field">
          <div class="sub-hdr">
            <span class="lbl">Teams</span>
            <button
              type="button"
              class="new-team-link"
              onclick={() => store.openCreateTeam()}
            >
              <Plus size={12} />
              <span>New team</span>
            </button>
          </div>
          {#if store.teams.length > 0}
            <div class="team-pills">
              {#each store.teams as team (team.id)}
                {@const active = isTeamSelected(team)}
                <button
                  type="button"
                  class="team-pill"
                  class:active
                  disabled={team.members.length === 0}
                  title={team.description || team.name}
                  onclick={() => toggleTeam(team)}
                >
                  <span class="team-dot" style:background={team.color}></span>
                  <span class="team-pill-name">{team.name}</span>
                  {#if team.members.length > 0}
                    <span class="team-mini-stack">
                      {#each team.members.slice(0, 3) as m (m.bot_id)}
                        <span class="team-mini-av">
                          <BotAvatar shape={m.shape} color={m.color} size={15} outlined={true} />
                        </span>
                      {/each}
                    </span>
                  {/if}
                  <span class="team-pill-count">{team.members.length}</span>
                  {#if active}
                    <span class="pill-check"><Check size={12} strokeWidth={2.6} /></span>
                  {/if}
                </button>
              {/each}
            </div>
          {:else}
            <div class="empty-teams-hint">No teams yet. Create a team to add groups of bots in one click.</div>
          {/if}
        </div>

        <div class="field">
          <span class="lbl">Individual Bots ({selectedIds.length} selected)</span>
          <div class="bot-pills">
            {#each store.bots as bot (bot.id)}
              {@const active = selectedIds.includes(bot.id)}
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
          {#if selectedIds.length === 0}
            <span class="participant-warn">Select at least one Team or Bot participant to create a Thread.</span>
          {/if}
        </div>

        <label class="field">
          <span class="lbl">Kickoff message <span class="opt">(optional)</span></span>
          <textarea
            class="textarea selectable"
            rows="2"
            placeholder="Post an opening prompt or context for the room..."
            bind:value={initialMessage}
          ></textarea>
        </label>
      </div>

      <footer class="modal-foot">
        <button class="btn-cancel" disabled={creating} onclick={closeModal}>
          Cancel
        </button>
        <button
          class="btn-create"
          disabled={!canSubmit}
          onclick={submit}
        >
          {creating ? 'Creating…' : `Create #${slugPreview}`}
        </button>
      </footer>
    {/if}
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
    z-index: 320;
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
    background: var(--accent-soft);
    color: var(--accent-color);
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

  .empty-body {
    padding: 20px 18px;
  }

  .empty-body p {
    margin: 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    line-height: 1.5;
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

  .slug-hint {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .slug-hint strong {
    color: var(--accent-color);
    font-weight: 500;
  }

  .sub-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .new-team-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--accent-color);
    padding: 2px 7px;
    border-radius: 999px;
    transition: background 0.12s ease;
  }

  .new-team-link:hover {
    background: var(--accent-soft);
  }

  .team-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  .team-pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 6px 10px;
    border-radius: 11px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .team-pill:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .team-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-strong);
  }

  .team-pill:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .team-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .team-pill-name {
    font-weight: 500;
  }

  .team-mini-stack {
    display: inline-flex;
    align-items: center;
  }

  .team-mini-av {
    display: inline-flex;
    margin-left: -4px;
  }

  .team-mini-av:first-child {
    margin-left: 0;
  }

  .team-pill-count {
    font-size: 11px;
    color: var(--text-muted);
    font-weight: 500;
  }

  .empty-teams-hint {
    font-size: 12px;
    color: var(--text-muted);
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

  .participant-warn {
    font-size: 11.5px;
    color: var(--danger);
  }

  .modal-foot {
    padding: 12px 18px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    justify-content: flex-end;
    gap: 8px;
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

  .engine-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .engine-card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 5px;
    padding: 10px 11px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    text-align: left;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .engine-card:hover {
    background: var(--bg-surface-hover);
  }

  .engine-card.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--text-strong);
  }

  .engine-card-head {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .engine-ico {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .engine-card.active .engine-ico {
    color: var(--accent-color);
  }

  .engine-ico.swarm {
    color: #a855f7;
  }

  .engine-title {
    font-size: 12.5px;
    font-weight: 600;
    line-height: 1.25;
    flex: 1;
    min-width: 0;
  }

  .engine-check {
    color: var(--accent-color);
    display: inline-flex;
    flex-shrink: 0;
  }

  .engine-desc {
    font-size: 11px;
    line-height: 1.38;
    color: var(--text-muted);
  }

  .dir-input-row {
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
    transition: background 0.12s ease;
  }

  .dir-browse-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }
</style>
