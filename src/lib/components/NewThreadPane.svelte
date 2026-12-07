<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import {
    Hash,
    X,
    Check,
    Plus,
    Folder,
    Sparkles,
    Users,
    ArrowUp,
    ChevronDown
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { Project, Team } from '../types';

  let goal = $state('');
  let selectedTeamId = $state<string | null>(null);
  let selectedProjectIds = $state<string[]>([]);
  let creating = $state(false);
  let projectsOpen = $state(false);
  let teamOpen = $state(false);

  let goalTextareaEl: HTMLTextAreaElement | undefined = $state();
  let projectsTriggerEl: HTMLButtonElement | undefined = $state();
  let teamTriggerEl: HTMLButtonElement | undefined = $state();
  let projectsPopoverEl: HTMLDivElement | undefined = $state();
  let teamPopoverEl: HTMLDivElement | undefined = $state();

  let knownProjectIds = untrack(() => new Set(store.projects.map((p) => p.id)));
  let knownTeamIds = untrack(() => new Set(store.teams.map((t) => t.id)));

  function validMemberBotIds(team: Team, validBotIds: Set<string>): string[] {
    return team.members.map((m) => m.bot_id).filter((id) => validBotIds.has(id));
  }

  function autoResize() {
    if (!goalTextareaEl) return;
    goalTextareaEl.style.height = 'auto';
    const maxH = Math.max(220, Math.floor(window.innerHeight * 0.38));
    goalTextareaEl.style.height = Math.min(goalTextareaEl.scrollHeight, maxH) + 'px';
  }

  async function focusGoalInput() {
    await tick();
    requestAnimationFrame(() => {
      autoResize();
      goalTextareaEl?.focus();
    });
  }

  // Re-initialize transient fleeting form whenever a new fleeting session opens
  $effect(() => {
    const _sessionId = store.createThreadSessionId;
    untrack(() => {
      const validBotIds = new Set(store.bots.map((b) => b.id));
      const validProjectIds = new Set(store.projects.map((p) => p.id));

      const presetTeam =
        store.createThreadPresetTeamId
          ? (store.teams.find(
              (t) =>
                t.id === store.createThreadPresetTeamId &&
                validMemberBotIds(t, validBotIds).length > 0
            ) ?? null)
          : null;

      const presetProjectId =
        store.createThreadPresetProjectId && validProjectIds.has(store.createThreadPresetProjectId)
          ? store.createThreadPresetProjectId
          : null;

      let nextProjects: string[] = [];
      if (presetProjectId) {
        const teamProjs =
          presetTeam?.projects
            ?.map((p) => p.id)
            .filter((id) => validProjectIds.has(id) && id !== presetProjectId) ?? [];
        nextProjects = [presetProjectId, ...teamProjs];
      } else if (presetTeam?.projects?.length) {
        nextProjects = presetTeam.projects
          .map((p) => p.id)
          .filter((id) => validProjectIds.has(id));
      }

      goal = '';
      selectedTeamId = presetTeam?.id ?? null;
      selectedProjectIds = nextProjects;
      projectsOpen = false;
      teamOpen = false;
      void focusGoalInput();
    });
  });

  // Auto-select newly created projects while open, and prune deleted projects
  $effect(() => {
    const currentIds = new Set(store.projects.map((p) => p.id));
    untrack(() => {
      const addedIds = store.projects
        .filter((p) => !knownProjectIds.has(p.id))
        .map((p) => p.id);

      let next = selectedProjectIds.filter((id) => currentIds.has(id));
      for (const addedId of addedIds) {
        if (!next.includes(addedId)) {
          next = [...next, addedId];
        }
      }
      if (
        next.length !== selectedProjectIds.length ||
        next.some((id, idx) => id !== selectedProjectIds[idx])
      ) {
        selectedProjectIds = next;
      }
      knownProjectIds = currentIds;
    });
  });

  // Auto-select newly created teams (with members) while open, and reset if selected team disappears
  $effect(() => {
    const currentIds = new Set(store.teams.map((t) => t.id));
    const validBotIds = new Set(store.bots.map((b) => b.id));
    untrack(() => {
      const addedTeam = store.teams.find(
        (t) => !knownTeamIds.has(t.id) && validMemberBotIds(t, validBotIds).length > 0
      );

      if (addedTeam) {
        selectedTeamId = addedTeam.id;
      } else if (selectedTeamId) {
        const active = store.teams.find((t) => t.id === selectedTeamId);
        if (!active || validMemberBotIds(active, validBotIds).length === 0) {
          selectedTeamId = null;
        }
      }
      knownTeamIds = currentIds;
    });
  });

  const validBotIdSet = $derived(new Set(store.bots.map((b) => b.id)));

  const selectedProjects = $derived(
    selectedProjectIds
      .map((id) => store.projects.find((p) => p.id === id) ?? null)
      .filter((p): p is Project => p !== null)
  );

  const selectedTeam = $derived(
    selectedTeamId ? (store.teams.find((t) => t.id === selectedTeamId) ?? null) : null
  );

  const suggestedTeamForProjects = $derived.by(() => {
    if (selectedTeamId !== null || selectedProjectIds.length === 0) return null;
    const selectedSet = new Set(selectedProjectIds);
    let best: { team: Team; matchedProject: Project; overlap: number } | null = null;

    for (const team of store.teams) {
      if (validMemberBotIds(team, validBotIdSet).length === 0) continue;
      const matched = (team.projects ?? []).filter((p) => selectedSet.has(p.id));
      if (matched.length === 0) continue;
      if (!best || matched.length > best.overlap) {
        best = { team, matchedProject: matched[0], overlap: matched.length };
      }
    }
    return best;
  });

  const trimmedGoal = $derived(goal.trim());
  const canSubmit = $derived(
    Boolean(trimmedGoal.length > 0 && store.bots.length > 0 && !creating && !store.createThreadSubmitting)
  );

  function deriveInitialTitle(text: string): string {
    const firstLine =
      text
        .split('\n')
        .map((line) => line.trim())
        .find((line) => line.length > 0) ?? '';
    const collapsed = firstLine.replace(/\s+/g, ' ').trim();
    if (!collapsed) return 'New Thread';
    if (collapsed.length <= 48) return collapsed;
    return `${collapsed.slice(0, 47).trimEnd()}…`;
  }

  function resolveParticipantIds(): string[] {
    const cosId =
      store.chiefOfStaffBot?.id && validBotIdSet.has(store.chiefOfStaffBot.id)
        ? store.chiefOfStaffBot.id
        : null;

    if (selectedTeam) {
      const memberIds = validMemberBotIds(selectedTeam, validBotIdSet);
      if (memberIds.length > 0) {
        if (cosId && !memberIds.includes(cosId)) {
          return [cosId, ...memberIds];
        }
        return memberIds;
      }
    }

    if (cosId) return [cosId];
    return store.bots[0] ? [store.bots[0].id] : [];
  }

  function toggleProject(id: string) {
    if (selectedProjectIds.includes(id)) {
      selectedProjectIds = selectedProjectIds.filter((x) => x !== id);
    } else {
      selectedProjectIds = [...selectedProjectIds, id];
    }
  }

  function selectTeam(id: string | null) {
    selectedTeamId = id;
    teamOpen = false;
    teamTriggerEl?.focus();
  }

  const hasGlobalModalOpen = $derived(
    Boolean(
      store.projectModalOpen ||
        store.teamModalOpen ||
        store.searchOpen ||
        store.settingsOpen ||
        store.createBotOpen ||
        store.connectAppsOpen ||
        store.teamBotsOpen ||
        store.shortcutsOpen ||
        store.computerModalOpen ||
        store.teachTaskOpen ||
        store.deleteTarget ||
        store.deleteThreadTarget ||
        store.voiceOverlayOpen ||
        store.lightboxAttachment
    )
  );

  $effect(() => {
    if (hasGlobalModalOpen) {
      projectsOpen = false;
      teamOpen = false;
    }
  });

  function closePopovers() {
    projectsOpen = false;
    teamOpen = false;
  }

  function getPopoverItems(kind: 'projects' | 'team'): HTMLButtonElement[] {
    const popoverEl = kind === 'projects' ? projectsPopoverEl : teamPopoverEl;
    if (!popoverEl) return [];
    return Array.from(popoverEl.querySelectorAll<HTMLButtonElement>('.pop-item:not(:disabled)'));
  }

  async function focusPopoverOnOpen(kind: 'projects' | 'team', preferEdge: 'first' | 'last' | 'selected' = 'selected') {
    await tick();
    const items = getPopoverItems(kind);
    if (items.length === 0) return;
    if (preferEdge === 'last') {
      items[items.length - 1].focus();
      return;
    }
    if (preferEdge === 'selected') {
      const selected = items.find((el) => el.classList.contains('selected'));
      if (selected) {
        selected.focus();
        return;
      }
    }
    items[0].focus();
  }

  function togglePopover(kind: 'projects' | 'team') {
    if (kind === 'projects') {
      const next = !projectsOpen;
      teamOpen = false;
      projectsOpen = next;
      if (next) void focusPopoverOnOpen('projects', 'selected');
    } else {
      const next = !teamOpen;
      projectsOpen = false;
      teamOpen = next;
      if (next) void focusPopoverOnOpen('team', 'selected');
    }
  }

  function handleTriggerKeydown(e: KeyboardEvent, kind: 'projects' | 'team') {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const isOpen = kind === 'projects' ? projectsOpen : teamOpen;
    const edge = e.key === 'ArrowUp' ? 'last' : 'first';
    if (!isOpen) {
      if (kind === 'projects') {
        teamOpen = false;
        projectsOpen = true;
      } else {
        projectsOpen = false;
        teamOpen = true;
      }
      void focusPopoverOnOpen(kind, edge);
    } else {
      void focusPopoverOnOpen(kind, edge);
    }
  }

  function handlePopoverKeydown(e: KeyboardEvent, kind: 'projects' | 'team') {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const items = getPopoverItems(kind);
    if (items.length === 0) return;

    e.preventDefault();
    const currentIdx = items.indexOf(document.activeElement as HTMLButtonElement);

    if (e.key === 'Home') {
      items[0].focus();
    } else if (e.key === 'End') {
      items[items.length - 1].focus();
    } else if (e.key === 'ArrowDown') {
      const nextIdx = currentIdx < 0 ? 0 : (currentIdx + 1) % items.length;
      items[nextIdx].focus();
    } else if (e.key === 'ArrowUp') {
      const prevIdx = currentIdx < 0 ? items.length - 1 : (currentIdx - 1 + items.length) % items.length;
      items[prevIdx].focus();
    }
  }

  function handleWindowKeydownCapture(e: KeyboardEvent) {
    if (e.key !== 'Escape' || hasGlobalModalOpen) return;
    if (projectsOpen || teamOpen) {
      e.preventDefault();
      e.stopPropagation();
      const wasProjects = projectsOpen;
      closePopovers();
      if (wasProjects) projectsTriggerEl?.focus();
      else teamTriggerEl?.focus();
    }
  }

  function handleDismiss() {
    if (creating || store.createThreadSubmitting) return;
    store.closeCreateThread();
  }

  async function submit() {
    if (!canSubmit) return;
    const goalText = trimmedGoal;
    const participantIds = resolveParticipantIds();
    if (participantIds.length === 0) return;

    creating = true;
    store.createThreadSubmitting = true;
    closePopovers();
    try {
      await store.createThread({
        title: deriveInitialTitle(goalText),
        topic: goalText,
        initial_message: goalText,
        participant_ids: participantIds,
        project_ids: selectedProjectIds,
        team_ids: [],
        created_by_bot_id: store.chiefOfStaffBot?.id ?? null
      });
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create thread');
    } finally {
      creating = false;
      store.createThreadSubmitting = false;
    }
  }

  function handleGoalKeydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (projectsOpen || teamOpen) {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        closePopovers();
        return;
      }
    }
    if (store.settings.send_with_cmd_enter) {
      if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
        e.preventDefault();
        void submit();
      }
    } else if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void submit();
    }
  }

  onDestroy(() => {
    store.createThreadSubmitting = false;
  });
</script>

<svelte:window onclick={closePopovers} onkeydowncapture={handleWindowKeydownCapture} />

<section class="new-thread-shell" aria-label="New fleeting thread">
  <header class="thread-header">
    <div class="header-left">
      <span class="hash-badge" aria-hidden="true"><Hash size={14} strokeWidth={2.2} /></span>
      <h2 class="thread-slug">New Thread</h2>
      <span class="fleeting-hint">Fleeting · starts on send</span>
    </div>

    <div class="header-actions">
      <button
        type="button"
        class="dismiss-btn"
        disabled={creating || store.createThreadSubmitting}
        onclick={handleDismiss}
        aria-label="Discard new thread"
        title="Discard (Esc)"
      >
        <X size={16} />
      </button>
    </div>
  </header>

  <div class="new-thread-body">
    {#if store.bots.length === 0}
      <div class="empty-card">
        <div class="empty-icon" aria-hidden="true">
          <Users size={22} />
        </div>
        <h3>Create a bot first</h3>
        <p>You need at least one bot in your workspace before starting a thread.</p>
        <div class="empty-actions">
          <button type="button" class="btn-secondary" onclick={handleDismiss}>
            Cancel
          </button>
          <button
            type="button"
            class="btn-primary"
            onclick={() => {
              store.closeCreateThread();
              store.createBotOpen = true;
            }}
          >
            Create a Bot
          </button>
        </div>
      </div>
    {:else}
      <div class="composer-stage">
        <div class="hero-copy">
          <h1>What would you like to work on?</h1>
          <p>
            Set a goal and optional project below. Your thread starts and auto-names itself when you send.
          </p>
        </div>

        <div class="composer-card">
          <div class="goal-wrap">
            <label for="new-thread-goal" class="sr-only">What's the goal for this thread?</label>
            <textarea
              id="new-thread-goal"
              bind:this={goalTextareaEl}
              bind:value={goal}
              class="goal-input selectable"
              rows="2"
              placeholder="Describe the goal for this thread…"
              spellcheck={store.settings.spellcheck}
              disabled={creating || store.createThreadSubmitting}
              oninput={autoResize}
              onkeydown={handleGoalKeydown}
            ></textarea>
          </div>

          <div class="context-bar">
            <div class="context-controls">
              <!-- Multi-select Projects Picker -->
              <div class="picker-anchor">
                <button
                  bind:this={projectsTriggerEl}
                  type="button"
                  class="ctx-pill"
                  class:active={selectedProjects.length > 0}
                  aria-expanded={projectsOpen}
                  aria-haspopup="dialog"
                  onclick={(e) => {
                    e.stopPropagation();
                    togglePopover('projects');
                  }}
                  onkeydown={(e) => handleTriggerKeydown(e, 'projects')}
                >
                  <Folder size={13} />
                  {#if selectedProjects.length === 0}
                    <span>No project (PC task)</span>
                  {:else if selectedProjects.length === 1}
                    <span
                      class="proj-dot"
                      style:background={selectedProjects[0].color}
                      aria-hidden="true"
                    ></span>
                    <span class="pill-label">{selectedProjects[0].name}</span>
                  {:else}
                    <span>{selectedProjects.length} projects</span>
                  {/if}
                  <ChevronDown size={12} class="pill-caret" />
                </button>

                {#if projectsOpen}
                  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                  <div
                    bind:this={projectsPopoverEl}
                    class="picker-popover projects-popover"
                    role="dialog"
                    aria-label="Select projects"
                    tabindex="-1"
                    onclick={(e) => e.stopPropagation()}
                    onkeydown={(e) => handlePopoverKeydown(e, 'projects')}
                  >
                    <div class="pop-header">
                      <span>Projects (optional)</span>
                      {#if selectedProjectIds.length > 0}
                        <button
                          type="button"
                          class="pop-clear"
                          onclick={() => (selectedProjectIds = [])}
                        >
                          Clear (PC task)
                        </button>
                      {/if}
                    </div>

                    {#if store.projects.length === 0}
                      <div class="pop-empty">No projects yet. Leave empty for a general PC task.</div>
                    {:else}
                      <div class="pop-list">
                        {#each store.projects as project (project.id)}
                          {@const active = selectedProjectIds.includes(project.id)}
                          <button
                            type="button"
                            class="pop-item"
                            class:selected={active}
                            aria-pressed={active}
                            title={project.path || project.name}
                            onclick={() => toggleProject(project.id)}
                          >
                            <span
                              class="item-dot"
                              style:background={project.color}
                              aria-hidden="true"
                            ></span>
                            <span class="item-main">
                              <span class="item-name">{project.name}</span>
                              {#if project.path}
                                <span class="item-sub">{project.path}</span>
                              {/if}
                            </span>
                            {#if active}
                              <span class="item-check" aria-hidden="true"><Check size={14} /></span>
                            {/if}
                          </button>
                        {/each}
                      </div>
                    {/if}

                    <div class="pop-footer">
                      <button
                        type="button"
                        class="pop-action"
                        onclick={() => {
                          projectsOpen = false;
                          store.openCreateProject();
                        }}
                      >
                        <Plus size={13} />
                        <span>New project</span>
                      </button>
                    </div>
                  </div>
                {/if}
              </div>

              <!-- Auto / Manual Team Picker -->
              <div class="picker-anchor">
                <button
                  bind:this={teamTriggerEl}
                  type="button"
                  class="ctx-pill"
                  class:active={selectedTeam !== null}
                  aria-expanded={teamOpen}
                  aria-haspopup="dialog"
                  onclick={(e) => {
                    e.stopPropagation();
                    togglePopover('team');
                  }}
                  onkeydown={(e) => handleTriggerKeydown(e, 'team')}
                >
                  {#if selectedTeam}
                    <span
                      class="proj-dot"
                      style:background={selectedTeam.color}
                      aria-hidden="true"
                    ></span>
                    <span class="pill-label">{selectedTeam.name}</span>
                    <span class="mini-stack" aria-hidden="true">
                      {#each selectedTeam.members.slice(0, 3) as m (m.bot_id)}
                        <span class="mini-av">
                          <BotAvatar shape={m.shape} color={m.color} size={15} outlined={true} />
                        </span>
                      {/each}
                    </span>
                  {:else}
                    <Sparkles size={13} />
                    <span>Auto (Suggest team)</span>
                  {/if}
                  <ChevronDown size={12} class="pill-caret" />
                </button>

                {#if teamOpen}
                  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                  <div
                    bind:this={teamPopoverEl}
                    class="picker-popover team-popover"
                    role="dialog"
                    aria-label="Select team"
                    tabindex="-1"
                    onclick={(e) => e.stopPropagation()}
                    onkeydown={(e) => handlePopoverKeydown(e, 'team')}
                  >
                    <div class="pop-header">
                      <span>Team</span>
                    </div>

                    <div class="pop-list" role="listbox" aria-label="Available teams">
                      <button
                        type="button"
                        role="option"
                        class="pop-item"
                        class:selected={selectedTeamId === null}
                        aria-selected={selectedTeamId === null}
                        onclick={() => selectTeam(null)}
                      >
                        <span class="auto-badge" aria-hidden="true"><Sparkles size={13} /></span>
                        <span class="item-main">
                          <span class="item-name">Auto (Suggest team)</span>
                          <span class="item-sub">Chief of Staff recommends a team from your goal</span>
                        </span>
                        {#if selectedTeamId === null}
                          <span class="item-check" aria-hidden="true"><Check size={14} /></span>
                        {/if}
                      </button>

                      {#each store.teams as team (team.id)}
                        {@const validCount = validMemberBotIds(team, validBotIdSet).length}
                        {@const active = selectedTeamId === team.id}
                        <button
                          type="button"
                          role="option"
                          class="pop-item"
                          class:selected={active}
                          aria-selected={active}
                          disabled={validCount === 0}
                          onclick={() => selectTeam(team.id)}
                        >
                          <span
                            class="item-dot"
                            style:background={team.color}
                            aria-hidden="true"
                          ></span>
                          <span class="item-main">
                            <span class="item-name">{team.name}</span>
                            <span class="item-sub">
                              {validCount} {validCount === 1 ? 'bot' : 'bots'}
                            </span>
                          </span>
                          {#if team.members.length > 0}
                            <span class="mini-stack" aria-hidden="true">
                              {#each team.members.slice(0, 3) as m (m.bot_id)}
                                <span class="mini-av">
                                  <BotAvatar shape={m.shape} color={m.color} size={16} outlined={true} />
                                </span>
                              {/each}
                            </span>
                          {/if}
                          {#if active}
                            <span class="item-check" aria-hidden="true"><Check size={14} /></span>
                          {/if}
                        </button>
                      {/each}
                    </div>

                    <div class="pop-footer">
                      <button
                        type="button"
                        class="pop-action"
                        onclick={() => {
                          teamOpen = false;
                          store.openCreateTeam();
                        }}
                      >
                        <Plus size={13} />
                        <span>New team</span>
                      </button>
                    </div>
                  </div>
                {/if}
              </div>

              <!-- Project-linked Team Hint -->
              <div class="hint-live" aria-live="polite">
                {#if suggestedTeamForProjects}
                  <button
                    type="button"
                    class="team-hint-chip"
                    onclick={() => selectTeam(suggestedTeamForProjects.team.id)}
                    title={`Use ${suggestedTeamForProjects.team.name} for ${suggestedTeamForProjects.matchedProject.name}`}
                  >
                    <span
                      class="proj-dot"
                      style:background={suggestedTeamForProjects.team.color}
                      aria-hidden="true"
                    ></span>
                    <span>
                      Suggested for {suggestedTeamForProjects.matchedProject.name}:
                      <strong>{suggestedTeamForProjects.team.name}</strong>
                    </span>
                  </button>
                {/if}
              </div>
            </div>

            <button
              type="button"
              class="start-btn"
              class:ready={canSubmit}
              disabled={!canSubmit}
              onclick={() => void submit()}
              aria-label={creating || store.createThreadSubmitting ? 'Starting thread' : 'Start thread'}
            >
              <span>{creating || store.createThreadSubmitting ? 'Starting…' : 'Start Thread'}</span>
              <span class="send-ico" aria-hidden="true"><ArrowUp size={15} strokeWidth={2.4} /></span>
            </button>
          </div>

          {#if selectedProjects.length > 0}
            <div class="selected-chips" aria-label="Selected projects">
              {#each selectedProjects as proj (proj.id)}
                <span class="proj-chip">
                  <span class="proj-dot" style:background={proj.color} aria-hidden="true"></span>
                  <Folder size={11} aria-hidden="true" />
                  <span class="proj-chip-name">{proj.name}</span>
                  <button
                    type="button"
                    class="proj-chip-remove"
                    aria-label={`Remove project ${proj.name}`}
                    onclick={() => toggleProject(proj.id)}
                  >
                    <X size={11} />
                  </button>
                </span>
              {/each}
            </div>
          {/if}
        </div>

        <p class="shortcut-tip">
          {#if store.settings.send_with_cmd_enter}
            Press <kbd>⌘/Ctrl</kbd> + <kbd>Enter</kbd> to start · <kbd>Esc</kbd> to discard
          {:else}
            Press <kbd>Enter</kbd> to start · <kbd>Shift</kbd> + <kbd>Enter</kbd> for newline · <kbd>Esc</kbd> to discard
          {/if}
        </p>
      </div>
    {/if}
  </div>
</section>

<style>
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }

  .new-thread-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
    overflow: hidden;
  }

  .thread-header {
    height: 56px;
    padding: 10px 14px 10px 16px;
    background: linear-gradient(to bottom, var(--bg-chat) 65%, transparent 100%);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: nowrap;
    gap: 10px;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .header-left {
    flex: 1 1 0;
    min-width: 110px;
    display: flex;
    align-items: center;
    gap: 8px;
    overflow: hidden;
    -webkit-app-region: no-drag;
  }

  .hash-badge {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--bg-surface);
    color: var(--text-primary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .thread-slug {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .fleeting-hint {
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .header-actions {
    display: flex;
    align-items: center;
    -webkit-app-region: no-drag;
  }

  .dismiss-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .dismiss-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .dismiss-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .new-thread-body {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px 24px 48px;
    overflow-y: auto;
  }

  .composer-stage {
    width: 100%;
    max-width: 720px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .hero-copy {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 4px;
  }

  .hero-copy h1 {
    margin: 0;
    font-size: 22px;
    font-weight: 650;
    letter-spacing: -0.02em;
    color: var(--text-strong);
  }

  .hero-copy p {
    margin: 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .composer-card {
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 20px;
    padding: 14px 14px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.16);
    transition: border-color 0.15s ease;
  }

  .composer-card:focus-within {
    border-color: var(--accent-border);
  }

  .goal-wrap {
    display: flex;
  }

  .goal-input {
    width: 100%;
    min-height: 54px;
    resize: none;
    background: transparent;
    border: none;
    outline: none;
    color: var(--text-strong);
    font-family: inherit;
    font-size: 15px;
    line-height: 1.5;
    padding: 2px 4px;
  }

  .goal-input::placeholder {
    color: var(--text-muted);
  }

  .context-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .context-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .picker-anchor {
    position: relative;
    display: inline-flex;
  }

  .ctx-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    max-width: 240px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .ctx-pill:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .ctx-pill.active {
    background: var(--bg-surface-active);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .pill-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-pill :global(.pill-caret) {
    opacity: 0.65;
    flex-shrink: 0;
  }

  .proj-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .mini-stack {
    display: inline-flex;
    align-items: center;
    margin-left: 2px;
  }

  .mini-av {
    display: inline-flex;
    margin-left: -4px;
  }

  .mini-av:first-child {
    margin-left: 0;
  }

  .picker-popover {
    position: absolute;
    left: 0;
    bottom: calc(100% + 8px);
    width: 290px;
    max-width: calc(100vw - 48px);
    background: var(--bg-elevated, #1d1d21);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.28);
    z-index: 40;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .pop-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 9px 12px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    border-bottom: 1px solid var(--border-subtle);
  }

  .pop-clear {
    text-transform: none;
    letter-spacing: normal;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .pop-clear:hover {
    color: var(--text-strong);
  }

  .pop-list {
    max-height: 240px;
    overflow-y: auto;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pop-empty {
    padding: 14px 12px;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .pop-item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 9px;
    border-radius: 9px;
    text-align: left;
    color: var(--text-primary);
    transition: background 0.12s ease;
  }

  .pop-item:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .pop-item.selected {
    background: var(--bg-surface-active);
  }

  .pop-item:focus-visible,
  .pop-action:focus-visible {
    outline: 2px solid var(--accent-color, #4d9bff);
    outline-offset: -2px;
  }

  .pop-item:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .item-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .auto-badge {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: var(--accent-soft);
    color: var(--accent-color, #4d9bff);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .item-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .item-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-check {
    color: var(--accent-color, #4d9bff);
    display: inline-flex;
    flex-shrink: 0;
  }

  .pop-footer {
    border-top: 1px solid var(--border-subtle);
    padding: 6px;
  }

  .pop-action {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 9px;
    border-radius: 9px;
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .pop-action:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .hint-live {
    display: inline-flex;
    align-items: center;
  }

  .team-hint-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 3px 10px;
    border-radius: 999px;
    background: var(--accent-soft, rgba(77, 155, 255, 0.14));
    border: 1px solid var(--accent-border, rgba(77, 155, 255, 0.3));
    color: var(--text-strong);
    font-size: 12px;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .team-hint-chip:hover {
    background: rgba(77, 155, 255, 0.22);
    border-color: rgba(77, 155, 255, 0.48);
  }

  .start-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 34px;
    padding: 0 12px 0 14px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-muted);
    font-size: 13px;
    font-weight: 600;
    flex-shrink: 0;
    transition: background 0.14s ease, color 0.14s ease, transform 0.1s ease;
  }

  .start-btn.ready {
    background: var(--accent-color, #2f80ed);
    color: #ffffff;
  }

  .start-btn.ready:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .start-btn:disabled {
    cursor: default;
  }

  .send-ico {
    display: inline-flex;
    align-items: center;
  }

  .selected-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .proj-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 6px 3px 8px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
  }

  .proj-chip-name {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .proj-chip-remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    color: var(--text-muted);
  }

  .proj-chip-remove:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .shortcut-tip {
    margin: 0;
    text-align: center;
    font-size: 12px;
    color: var(--text-muted);
  }

  .shortcut-tip kbd {
    font-family: inherit;
    font-size: 11px;
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .empty-card {
    max-width: 400px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 28px 24px;
    border-radius: 18px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .empty-icon {
    width: 44px;
    height: 44px;
    border-radius: 12px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .empty-card h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .empty-card p {
    margin: 0;
    font-size: 13.5px;
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .empty-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 6px;
  }

  .btn-secondary,
  .btn-primary {
    height: 34px;
    padding: 0 14px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 600;
  }

  .btn-secondary {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .btn-secondary:hover {
    background: var(--bg-surface-active);
  }

  .btn-primary {
    background: var(--accent-color, #2f80ed);
    color: #ffffff;
  }

  .btn-primary:hover {
    filter: brightness(1.08);
  }

  .dismiss-btn:focus-visible,
  .ctx-pill:focus-visible,
  .pop-clear:focus-visible,
  .team-hint-chip:focus-visible,
  .start-btn:focus-visible,
  .proj-chip-remove:focus-visible,
  .btn-secondary:focus-visible,
  .btn-primary:focus-visible {
    outline: 2px solid var(--accent-color, #4d9bff);
    outline-offset: 2px;
  }
</style>
