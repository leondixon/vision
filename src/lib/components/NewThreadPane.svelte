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
    ChevronDown,
    AtSign,
    Ticket,
    BookOpen,
    Slash
  } from 'lucide-svelte';
  import UniversalMentionPopover from './UniversalMentionPopover.svelte';
  import SlashSkillPopover, { type BuiltinSlashCommand } from './SlashSkillPopover.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import { store } from '../stores/app.svelte';
  import { parseTicketRefLabel } from '../markdown';
  import type { ContextRef, Project, Skill } from '../types';

  let goal = $state('');
  let selectedProjectIds = $state<string[]>([]);
  let contextRefs = $state<ContextRef[]>([]);
  let selectedSkills = $state<Skill[]>([]);
  let mentionQuery = $state<string | null>(null);
  let mentionStart = $state(-1);
  let slashQuery = $state<string | null>(null);
  let slashStart = $state(-1);
  let mentionPopover: ReturnType<typeof UniversalMentionPopover> | undefined = $state();
  let slashPopover: ReturnType<typeof SlashSkillPopover> | undefined = $state();
  let creating = $state(false);
  let projectsOpen = $state(false);

  let goalTextareaEl: HTMLTextAreaElement | undefined = $state();
  let projectsTriggerEl: HTMLButtonElement | undefined = $state();
  let projectsPopoverEl: HTMLDivElement | undefined = $state();

  let knownProjectIds = untrack(() => new Set(store.projects.map((p) => p.id)));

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
      const validProjectIds = new Set(store.projects.map((p) => p.id));
      const presetProjectId =
        store.createThreadPresetProjectId && validProjectIds.has(store.createThreadPresetProjectId)
          ? store.createThreadPresetProjectId
          : null;

      goal = '';
      selectedProjectIds = presetProjectId ? [presetProjectId] : [];
      contextRefs = [];
      mentionQuery = null;
      mentionStart = -1;
      selectedSkills = [];
      projectsOpen = false;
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

  const selectedProjects = $derived(
    selectedProjectIds
      .map((id) => store.projects.find((p) => p.id === id) ?? null)
      .filter((p): p is Project => p !== null)
  );

  const trimmedGoal = $derived(goal.trim());
  const canSubmit = $derived(
    Boolean(trimmedGoal.length > 0 && !creating && !store.createThreadSubmitting)
  );

  function deriveInitialTitle(text: string): string {
    const firstLine =
      text
        .split('\n')
        .map((line) => line.trim())
        .find((line) => line.length > 0) ?? '';
    const collapsed = firstLine.replace(/\s+/g, ' ').trim();
    if (!collapsed) return 'New Chat';
    if (collapsed.length <= 48) return collapsed;
    return `${collapsed.slice(0, 47).trimEnd()}…`;
  }

  function toggleProject(id: string) {
    if (selectedProjectIds.includes(id)) {
      selectedProjectIds = selectedProjectIds.filter((x) => x !== id);
    } else {
      selectedProjectIds = [...selectedProjectIds, id];
    }
  }

  const hasGlobalModalOpen = $derived(
    Boolean(
      store.projectModalOpen ||
        store.searchOpen ||
        store.settingsOpen ||
        store.createBotOpen ||
        store.connectAppsOpen ||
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
    }
  });

  function closePopovers() {
    projectsOpen = false;
    mentionQuery = null;
    mentionStart = -1;
    slashQuery = null;
    slashStart = -1;
  }

  function detectMention() {
    if (!goalTextareaEl) return;
    const pos = goalTextareaEl.selectionStart ?? goal.length;
    const before = goal.slice(0, pos);
    const slashMatch = before.match(/(^|[\s([{"'])\/([A-Za-z0-9_-]{0,40})$/);
    if (slashMatch) {
      slashQuery = slashMatch[2] ?? '';
      slashStart = pos - (slashMatch[2]?.length ?? 0) - 1;
      mentionQuery = null;
      mentionStart = -1;
      projectsOpen = false;
      return;
    }
    slashQuery = null;
    slashStart = -1;

    const match = before.match(/(^|[\s([{"'])@([^\s@\n]{0,40})$/);
    if (match) {
      mentionQuery = match[2] ?? '';
      mentionStart = pos - (match[2]?.length ?? 0) - 1;
      projectsOpen = false;
      return;
    }
    mentionQuery = null;
    mentionStart = -1;
  }

  function clearSlashRange(replacement = '') {
    if (!goalTextareaEl) {
      slashQuery = null;
      slashStart = -1;
      return;
    }
    const pos = goalTextareaEl.selectionStart ?? goal.length;
    const start = slashStart >= 0 ? slashStart : pos;
    goal = goal.slice(0, start) + replacement + goal.slice(pos);
    slashQuery = null;
    slashStart = -1;
    requestAnimationFrame(() => {
      if (!goalTextareaEl) return;
      const cursor = start + replacement.length;
      goalTextareaEl.focus();
      goalTextareaEl.setSelectionRange(cursor, cursor);
      autoResize();
    });
  }

  function handleSelectSkill(skill: Skill) {
    if (!selectedSkills.some((s) => s.id === skill.id)) {
      selectedSkills = [...selectedSkills, skill];
    }
    clearSlashRange('');
  }

  function removeSelectedSkill(skillId: string) {
    selectedSkills = selectedSkills.filter((s) => s.id !== skillId);
  }

  function handleSelectCommand(cmd: BuiltinSlashCommand) {
    if (cmd.id === 'grill') {
      clearSlashRange('/grill ');
    } else if (cmd.id === 'swarm') {
      clearSlashRange('/swarm ');
    } else if (cmd.id === 'plan') {
      clearSlashRange('Investigate read-only first and draft a concrete step-by-step plan: ');
    } else if (cmd.id === 'review') {
      clearSlashRange('Review the current diff and summarize risks, edge cases, and test gaps: ');
    } else if (cmd.id === 'ask-linear') {
      clearSlashRange('');
      store.showToast('Start a Linear-linked chat first to ask teammates on Linear');
    }
  }

  function toggleSlashPicker() {
    if (slashQuery !== null) {
      slashQuery = null;
      slashStart = -1;
      return;
    }
    projectsOpen = false;
    mentionQuery = null;
    mentionStart = -1;
    slashStart = goalTextareaEl?.selectionStart ?? goal.length;
    slashQuery = '';
    goalTextareaEl?.focus();
  }

  function handleSelectContextRef(ref: ContextRef) {
    if (!contextRefs.some((r) => r.kind === ref.kind && r.id === ref.id)) {
      contextRefs = [...contextRefs, ref];
    }
    // Auto-select local project if picked via @project
    if (ref.kind === 'project' && store.projects.some((p) => p.id === ref.id)) {
      if (!selectedProjectIds.includes(ref.id)) {
        selectedProjectIds = [...selectedProjectIds, ref.id];
      }
    }
    if (!goalTextareaEl) return;
    const pos = goalTextareaEl.selectionStart ?? goal.length;
    const start = mentionStart >= 0 ? mentionStart : pos;
    const token = `@${ref.label} `;
    goal = goal.slice(0, start) + token + goal.slice(pos);
    mentionQuery = null;
    mentionStart = -1;
    requestAnimationFrame(() => {
      if (!goalTextareaEl) return;
      const cursor = start + token.length;
      goalTextareaEl.focus();
      goalTextareaEl.setSelectionRange(cursor, cursor);
      autoResize();
    });
  }

  function removeContextRef(ref: ContextRef) {
    contextRefs = contextRefs.filter((r) => !(r.kind === ref.kind && r.id === ref.id));
  }

  function getPopoverItems(): HTMLButtonElement[] {
    if (!projectsPopoverEl) return [];
    return Array.from(projectsPopoverEl.querySelectorAll<HTMLButtonElement>('.pop-item:not(:disabled)'));
  }

  async function focusPopoverOnOpen(preferEdge: 'first' | 'last' | 'selected' = 'selected') {
    await tick();
    const items = getPopoverItems();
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

  function toggleProjectsPopover() {
    const next = !projectsOpen;
    projectsOpen = next;
    if (next) void focusPopoverOnOpen('selected');
  }

  function handleTriggerKeydown(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const edge = e.key === 'ArrowUp' ? 'last' : 'first';
    if (!projectsOpen) {
      projectsOpen = true;
    }
    void focusPopoverOnOpen(edge);
  }

  function handlePopoverKeydown(e: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const items = getPopoverItems();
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
    if (projectsOpen) {
      e.preventDefault();
      e.stopPropagation();
      closePopovers();
      projectsTriggerEl?.focus();
    }
  }

  function handleDismiss() {
    if (creating || store.createThreadSubmitting) return;
    store.closeCreateThread();
  }

  async function submit() {
    if (!canSubmit) return;
    const goalText = trimmedGoal;

    const localProjectRefs = contextRefs
      .filter((r) => r.kind === 'project' && store.projects.some((p) => p.id === r.id))
      .map((r) => r.id);
    const mergedProjectIds = Array.from(new Set([...selectedProjectIds, ...localProjectRefs]));
    const kickoffMessage = goalText;
    const refsToSend = [...contextRefs];
    const skillIdsToSend = selectedSkills.map((s) => s.id);
    const modelOverride = store.composerModelOverride || null;

    creating = true;
    store.createThreadSubmitting = true;
    closePopovers();
    try {
      await store.createThread({
        title: deriveInitialTitle(goalText),
        topic: goalText,
        initial_message: kickoffMessage,
        participant_ids: [],
        project_ids: mergedProjectIds,
        created_by_bot_id: null,
        context_refs: refsToSend,
        model_override: modelOverride,
        skill_ids: skillIdsToSend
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
    if (slashQuery !== null && slashPopover?.handleKeydown(e)) {
      return;
    }
    if (mentionQuery !== null && mentionPopover?.handleKeydown(e)) {
      return;
    }
    if (projectsOpen) {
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
      <div class="composer-stage">
        <div class="hero-copy">
          <h1>What would you like to ship?</h1>
          <p>
            Type <code>@</code> to pull in any <strong>@project</strong>, Linear <strong>@ticket</strong>, past <strong>@chat</strong>, or <strong>@person</strong>.
          </p>
        </div>

        <div class="composer-card">
          <UniversalMentionPopover
            bind:this={mentionPopover}
            open={mentionQuery !== null}
            query={mentionQuery ?? ''}
            onSelectRef={handleSelectContextRef}
            onClose={() => {
              mentionQuery = null;
              mentionStart = -1;
            }}
          />

          <SlashSkillPopover
            bind:this={slashPopover}
            open={slashQuery !== null}
            query={slashQuery ?? ''}
            hasLinkedLinearTicket={contextRefs.some((r) => r.kind === 'ticket')}
            selectedSkillIds={selectedSkills.map((s) => s.id)}
            onSelectSkill={handleSelectSkill}
            onSelectCommand={handleSelectCommand}
            onClose={() => {
              slashQuery = null;
              slashStart = -1;
            }}
          />

          {#if selectedSkills.length > 0 || contextRefs.length > 0}
            <div class="ctx-refs-bar" role="list" aria-label="Attached skills and context references">
              {#each selectedSkills as sk (sk.id)}
                <span class="ctx-ref-chip kind-skill" role="listitem">
                  <span class="ctx-skill-label" title={sk.description || sk.name}>
                    <BookOpen size={11} class="ref-ico" />
                    <span>/{sk.name}</span>
                  </span>
                  <button
                    type="button"
                    class="ctx-ref-remove"
                    aria-label={`Remove /${sk.name} skill`}
                    onclick={() => removeSelectedSkill(sk.id)}
                  >
                    <X size={10.5} />
                  </button>
                </span>
              {/each}
              {#each contextRefs as ref (`${ref.kind}:${ref.id}`)}
                {@const ticket = ref.kind === 'ticket' ? parseTicketRefLabel(ref) : null}
                {@const chipTooltip =
                  ticket
                    ? `${ticket.code}${ticket.title ? ` — ${ticket.title}` : ''}`
                    : ref.subtitle
                      ? `${ref.label} — ${ref.subtitle}`
                      : ref.label}
                <span class="ctx-ref-chip kind-{ref.kind}" role="listitem">
                  <button
                    type="button"
                    class="ctx-ref-open"
                    title={`Preview ${chipTooltip}`}
                    onclick={() => store.openContextPreview(ref)}
                  >
                    {#if ref.kind === 'project'}
                      <Folder size={11} class="ref-ico" />
                      <span class="ref-name">{ref.label}</span>
                    {:else if ticket}
                      <Ticket size={11} class="ref-ico" />
                      <span class="ref-id">{ticket.code}</span>
                      {#if ticket.title}
                        <span class="ref-sep" aria-hidden="true">·</span>
                        <span class="ref-title">{ticket.title}</span>
                      {/if}
                    {:else if ref.kind === 'chat'}
                      <Hash size={11} class="ref-ico" />
                      <span class="ref-name">{ref.subtitle || ref.label}</span>
                    {:else}
                      <AtSign size={11} class="ref-ico" />
                      <span class="ref-name">{ref.label}</span>
                    {/if}
                  </button>
                  <button
                    type="button"
                    class="ctx-ref-remove"
                    aria-label={`Remove ${ticket ? ticket.code : ref.label} context`}
                    onclick={() => removeContextRef(ref)}
                  >
                    <X size={10.5} />
                  </button>
                </span>
              {/each}
            </div>
          {/if}

          <div class="goal-wrap">
            <label for="new-thread-goal" class="sr-only">What would you like to work on?</label>
            <textarea
              id="new-thread-goal"
              bind:this={goalTextareaEl}
              bind:value={goal}
              class="goal-input selectable"
              rows="2"
              placeholder="Describe what to build or fix… Type @ to attach @project, @ENG-123, @chat, @person"
              spellcheck={store.settings.spellcheck}
              disabled={creating || store.createThreadSubmitting}
              oninput={() => {
                autoResize();
                detectMention();
              }}
              onclick={detectMention}
              onkeydown={handleGoalKeydown}
            ></textarea>
          </div>

          <div class="context-bar">
            <div class="context-controls">
              <!-- Slash Skills Trigger -->
              <button
                type="button"
                class="slash-trigger-btn"
                class:active={slashQuery !== null}
                title="Slash skills & commands (/)"
                aria-label="Open slash skills and commands"
                aria-expanded={slashQuery !== null}
                onclick={(e) => {
                  e.stopPropagation();
                  toggleSlashPicker();
                }}
              >
                <Slash size={12} strokeWidth={2.2} />
              </button>

              <!-- Inline Model Picker -->
              <ModelPickerMenu />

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
                    toggleProjectsPopover();
                  }}
                  onkeydown={handleTriggerKeydown}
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
                    onkeydown={handlePopoverKeydown}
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
    height: 40px;
    padding: 0 14px 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: nowrap;
    gap: 10px;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .ctx-refs-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    padding: 10px 14px 0;
  }

  .ctx-ref-chip {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
    height: 23px;
    padding: 0 4px 0 6px;
    border-radius: 5px;
    font-size: 11.5px;
    font-weight: 500;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  .ctx-ref-open {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    height: 100%;
    padding: 0 2px 0 0;
    border: none;
    background: transparent;
    color: inherit;
    font-size: inherit;
    font-weight: inherit;
    cursor: pointer;
  }

  .ctx-ref-open:hover {
    text-decoration: underline;
  }

  .ctx-ref-open :global(.ref-ico) {
    flex-shrink: 0;
  }

  .ctx-ref-open .ref-id {
    flex-shrink: 0;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    font-weight: 600;
  }

  .ctx-ref-open .ref-sep {
    flex-shrink: 0;
    opacity: 0.48;
  }

  .ctx-ref-open .ref-title {
    max-width: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 450;
    opacity: 0.9;
  }

  .ctx-ref-open .ref-name {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-ref-chip.kind-ticket {
    background: rgba(94, 106, 210, 0.14);
    border-color: rgba(94, 106, 210, 0.34);
    color: #a5aeff;
  }

  .ctx-ref-chip.kind-project {
    background: rgba(16, 185, 129, 0.12);
    border-color: rgba(16, 185, 129, 0.3);
    color: #34d399;
  }

  .ctx-ref-chip.kind-chat {
    background: rgba(56, 189, 248, 0.12);
    border-color: rgba(56, 189, 248, 0.3);
    color: #7dd3fc;
  }

  .ctx-ref-chip.kind-person {
    background: rgba(148, 163, 184, 0.14);
    border-color: rgba(148, 163, 184, 0.3);
    color: #cbd5e1;
  }

  .ctx-ref-chip.kind-skill {
    background: rgba(16, 185, 129, 0.13);
    border-color: rgba(16, 185, 129, 0.32);
    color: #34d399;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-skill {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #047857;
  }

  .ctx-skill-label {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-family: var(--font-mono, ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 11px;
    font-weight: 600;
  }

  .slash-trigger-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
    transition: background-color 110ms ease, border-color 110ms ease, color 110ms ease;
  }

  .slash-trigger-btn:hover,
  .slash-trigger-btn.active {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-ticket {
    background: rgba(94, 106, 210, 0.1);
    border-color: rgba(94, 106, 210, 0.3);
    color: #4650b5;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-project {
    background: rgba(16, 185, 129, 0.1);
    border-color: rgba(16, 185, 129, 0.3);
    color: #047857;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-chat {
    background: rgba(14, 165, 233, 0.1);
    border-color: rgba(14, 165, 233, 0.3);
    color: #0369a1;
  }

  :global(:root[data-theme='light']) .ctx-ref-chip.kind-person {
    background: rgba(100, 116, 139, 0.1);
    border-color: rgba(100, 116, 139, 0.28);
    color: #334155;
  }

  .ctx-ref-remove {
    flex-shrink: 0;
    width: 15px;
    height: 15px;
    border-radius: 4px;
    border: none;
    background: transparent;
    color: inherit;
    opacity: 0.7;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .ctx-ref-remove:hover {
    opacity: 1;
    background: rgba(255, 255, 255, 0.12);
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
    position: relative;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    padding: 14px 14px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.22);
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
