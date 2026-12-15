<script lang="ts">
  import {
    Play,
    X,
    RotateCcw,
    CheckCircle2,
    ArrowUpRight,
    Send,
    Ticket,
    ShieldCheck,
    GitPullRequest,
    MessageSquare,
    SlidersHorizontal,
    RefreshCw,
    AlertTriangle,
    Cloud,
    Laptop,
    Square,
    Pause,
    Pencil,
    Zap,
    FolderOpen,
    GitBranch,
    GitFork,
    Bot,
    Cpu,
    Folder,
    ExternalLink,
    Check,
    Clock,
    Copy,
    ArrowDown,
    ChevronRight,
    UserPlus
  } from 'lucide-svelte';
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import { handleMarkdownClickEvent, renderMarkdown } from '../markdown';
  import { registerEscapeLayer } from '../escapeStack';
  import { createStickToBottomController, type StickToBottomController } from '../stickToBottom';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import {
    PERSONA_HEALTH_LABELS,
    cardActionLabel,
    formatAge,
    formatAgo,
    formatDayLabel,
    formatScheduleInterval,
    messageDayKey,
    personaHealth,
    personaScheduleLine,
    personaRuntimeDescription,
    personaRuntimeLabel,
    shortenHomePath,
    urlHost
  } from '../teamDisplay';
  import type { PersonaBuilderDraft, TeamActionCard, TeamMessage, TeamTrigger } from '../teamTypes';
  import PermissionCard from './PermissionCard.svelte';
  import RobotAvatar from './RobotAvatar.svelte';
  import TeamPersonaBuilder from './TeamPersonaBuilder.svelte';
  import TeamPersonaModal from './TeamPersonaModal.svelte';

  interface Props {
    /** Only the centered main-workspace layout exists; kept so existing call sites type-check. */
    variant?: 'full';
  }

  const _props: Props = $props();

  const CLOCK_TICK_MS = 30_000;
  const RECENT_RUNS_LIMIT = 10;

  const KIND_LABELS: Record<TeamActionCard['kind'], string> = {
    linear: 'Linear',
    pr: 'PR',
    qa: 'QA',
    chat: 'Chat'
  };

  // Mirrors the source ids the bot editor offers; unknown ids render verbatim.
  const SOURCE_LABELS: Record<string, string> = {
    linear: 'Linear',
    chats: 'Chats'
  };

  const TRIGGER_STATUS_LABELS: Record<TeamTrigger['status'], string> = {
    queued: 'queued',
    running: 'running',
    done: 'done',
    failed: 'failed'
  };

  let draft = $state('');
  let sending = $state(false);
  let personaModal = $state<{
    personaId: string | null;
    startNew: boolean;
    draft?: PersonaBuilderDraft | null;
  } | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);

  let triggerOpen = $state(false);
  let triggerEvent = $state('');
  let triggerSource = $state('manual');
  let triggerPayload = $state('');
  let triggerError = $state<string | null>(null);
  let triggering = $state(false);
  let stopping = $state(false);
  let pathCopied = $state(false);
  let pathCopiedTimer: ReturnType<typeof setTimeout> | null = null;

  let columnEl = $state<HTMLDivElement | null>(null);
  let scroller: StickToBottomController | null = null;
  let pinned = $state(true);
  let showJumpPill = $state(false);
  let newCount = $state(0);
  // Non-reactive: feed size last seen, so only arrivals while scrolled up count as "new".
  let lastFeedSize = 0;

  let confirmingReset = $state(false);
  let resetting = $state(false);
  let resetCancelBtn = $state<HTMLButtonElement | null>(null);
  let runsOpen = $state(false);
  let togglingEnabled = $state(false);
  let nowMs = $state(Date.now());

  const selectedPersona = $derived(
    teamStore.selectedPersona === 'all' ? undefined : teamStore.getPersona(teamStore.selectedPersona)
  );
  const showBuilder = $derived(teamStore.builderVisible);
  const selectedRunning = $derived(
    selectedPersona ? teamStore.isPersonaRunning(selectedPersona.id) : false
  );
  const selectedHealth = $derived(
    selectedPersona ? personaHealth(selectedPersona, selectedRunning) : null
  );
  const selectedAgentName = $derived(
    selectedPersona ? personaRuntimeLabel(selectedPersona, store.agents) : ''
  );

  const isRemote = $derived(teamStore.brainConfig.mode === 'remote');
  const connectionTone = $derived.by((): 'ok' | 'warn' | 'bad' => {
    const status = teamStore.connectionStatus;
    if (status === 'connected') return 'ok';
    if (status === 'connecting') return 'warn';
    if (status === 'error') return 'bad';
    return isRemote ? 'bad' : 'ok';
  });
  const connectionLabel = $derived(isRemote ? 'Cloud Brain' : 'Local');
  const connectionStatusText = $derived(
    {
      connected: 'connected',
      connecting: 'connecting',
      disconnected: 'disconnected',
      error: 'connection error'
    }[teamStore.connectionStatus]
  );

  const runningPersonas = $derived(teamStore.personas.filter((p) => teamStore.isPersonaRunning(p.id)));
  const replyPersona = $derived(teamStore.getPersona(teamStore.replyPendingPersonaId));
  const activityText = $derived.by(() => {
    if (replyPersona) return `${replyPersona.name} is typing…`;
    if (selectedPersona) {
      return selectedRunning ? `${selectedPersona.name} is working…` : '';
    }
    if (runningPersonas.length === 1) return `${runningPersonas[0].name} is working…`;
    if (runningPersonas.length > 1) return `${runningPersonas.length} bots are working…`;
    if (teamStore.replyPendingPersonaId) return 'A bot is typing…';
    return '';
  });
  const activityPersona = $derived(replyPersona ?? selectedPersona ?? runningPersonas[0]);

  const triggerActivity = $derived.by(() => {
    const t = teamStore.latestTriggerActivity;
    if (!t) return null;
    if (selectedPersona && t.personaId !== selectedPersona.id) return null;
    return t;
  });
  const triggerActivityPersona = $derived(teamStore.getPersona(triggerActivity?.personaId));

  const teamPermissions = $derived(
    store.pendingPermissions.filter((p) =>
      selectedPersona
        ? p.chat_id === `team:${selectedPersona.id}`
        : p.chat_id.startsWith('team:')
    )
  );

  const pendingTotal = $derived(
    selectedPersona ? teamStore.pendingCountByPersona(selectedPersona.id) : teamStore.pendingCount
  );

  const runCheckLabel = $derived(
    selectedPersona ? `Run check for ${selectedPersona.name}` : 'Run check for all active bots'
  );

  const composerPlaceholder = $derived(
    selectedPersona ? `Message ${selectedPersona.name} (${selectedPersona.role})…` : 'Message your bots…'
  );

  // Keyed on the id: the persona object is rebuilt whenever its running state changes.
  const selectedPersonaId = $derived(selectedPersona?.id ?? null);

  const scheduleLine = $derived(selectedPersona ? personaScheduleLine(selectedPersona, nowMs) : '');
  const recentRuns = $derived(
    selectedPersonaId ? teamStore.triggersForPersona(selectedPersonaId).slice(0, RECENT_RUNS_LIMIT) : []
  );
  const activeRun = $derived(selectedPersonaId ? teamStore.activeTriggerFor(selectedPersonaId) : undefined);
  const failedRunCount = $derived(recentRuns.filter((t) => t.status === 'failed').length);

  const scheduleInterval = $derived(
    selectedPersona ? formatScheduleInterval(selectedPersona.scheduleMinutes) : ''
  );
  const lastRunAge = $derived.by(() => {
    const at = selectedPersona?.lastRunAt;
    const t = at ? Date.parse(at) : NaN;
    return Number.isNaN(t) ? '' : formatAge(nowMs - t);
  });
  const botMessageCount = $derived(
    selectedPersonaId ? teamStore.messages.filter((m) => m.personaId === selectedPersonaId).length : 0
  );
  const feedMessageCount = $derived(teamStore.filteredMessages.length);
  const enabledCount = $derived(teamStore.personas.filter((p) => p.enabled).length);
  const firstPendingCardId = $derived(
    teamStore.filteredMessages.find((m) => m.actionCard?.status === 'pending')?.actionCard?.id ?? null
  );

  const feedSize = $derived(teamStore.filteredMessages.length + teamPermissions.length);

  onMount(() => {
    const timer = setInterval(() => (nowMs = Date.now()), CLOCK_TICK_MS);
    return () => clearInterval(timer);
  });

  onDestroy(() => {
    if (pathCopiedTimer) clearTimeout(pathCopiedTimer);
  });

  $effect(() => {
    const node = scrollEl;
    const contentEl = columnEl;
    if (!node) return;
    const controller = untrack(() =>
      createStickToBottomController(node, {
        contentEl,
        onStateChange: (state) => {
          pinned = state.pinned;
          showJumpPill = state.showJumpPill;
          if (state.pinned) newCount = 0;
        }
      })
    );
    scroller = controller;
    return () => {
      controller.destroy();
      if (scroller === controller) scroller = null;
    };
  });

  $effect(() => {
    if (!confirmingReset) return;
    return untrack(() =>
      registerEscapeLayer('team-reset-confirm', () => {
        if (resetting) return false;
        cancelReset();
      })
    );
  });

  // Only count arrivals while the reader is scrolled up; pinned readers follow the feed.
  $effect(() => {
    const size = feedSize;
    untrack(() => {
      const added = size - lastFeedSize;
      lastFeedSize = size;
      if (added <= 0) return;
      if (scroller && !scroller.isPinned()) newCount += added;
      else void tick().then(() => scroller?.notifyContentChanged());
    });
  });

  // Switching persona closes the trigger form, jumps to the newest message, and loads that
  // persona's trigger history.
  $effect(() => {
    const id = selectedPersonaId;
    triggerOpen = false;
    triggerError = null;
    pathCopied = false;
    confirmingReset = false;
    untrack(() => {
      newCount = 0;
      lastFeedSize = feedSize;
      void tick().then(() => scroller?.scrollToBottom({ smooth: false, forcePin: true }));
    });
    if (!id) return;
    void teamStore.loadTriggers(id, RECENT_RUNS_LIMIT).catch(() => {});
  });

  $effect(() => {
    if (confirmingReset && resetCancelBtn) resetCancelBtn.focus();
  });

  function jumpToPending() {
    if (!firstPendingCardId) return;
    const el = document.getElementById(`team-card-${firstPendingCardId}`);
    if (!el) return;
    const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    el.scrollIntoView({ block: 'center', behavior: reduceMotion ? 'auto' : 'smooth' });
    el.focus({ preventScroll: true });
  }

  function openEditor(personaId: string) {
    personaModal = { personaId, startNew: false };
  }

  async function toggleEnabled() {
    const persona = selectedPersona;
    if (!persona || togglingEnabled) return;
    togglingEnabled = true;
    const next = !persona.enabled;
    try {
      await teamStore.updatePersona(persona.id, { enabled: next });
      if (!next) triggerOpen = false;
      store.showToast(next ? `Resumed ${persona.name}` : `Paused ${persona.name}`);
    } catch (err) {
      reportError(err, `Failed to update ${persona.name}`);
    } finally {
      togglingEnabled = false;
    }
  }

  function jumpToLatest() {
    newCount = 0;
    scroller?.scrollToBottom({ smooth: true, forcePin: true });
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onOpenFile: (filePath, lineStart, lineEnd) =>
        void store.openDocFile(filePath, lineStart, lineEnd),
      onCopyCode: async (code) => {
        try {
          if (window.clankers?.copyText) await window.clankers.copyText(code);
          else await navigator.clipboard.writeText(code);
          store.showToast('Code copied', { variant: 'success' });
          return true;
        } catch (err) {
          reportError(err, 'Copy failed');
          return false;
        }
      },
      onOpenUrl: (url) => {
        store.openExternalUrl(url);
      }
    });
  }

  function showDaySeparator(messages: TeamMessage[], index: number): boolean {
    const key = messageDayKey(messages[index].createdAt);
    if (!key) return false;
    return index === 0 || messageDayKey(messages[index - 1].createdAt) !== key;
  }

  function runTimestamp(t: TeamTrigger): string {
    return t.finishedAt ?? t.startedAt ?? t.createdAt;
  }

  function absoluteTime(iso: string): string {
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? '' : d.toLocaleString();
  }

  function reportError(err: unknown, fallback: string) {
    store.showToast(err instanceof Error && err.message ? err.message : fallback, {
      variant: 'error'
    });
  }

  function openBrainSettings() {
    store.settingsTab = 'brain';
    store.settingsOpen = true;
  }

  async function handleRunCheck() {
    if (selectedPersona ? selectedRunning : teamStore.isAnyRunning) return;
    try {
      if (selectedPersona) await teamStore.runPersona(selectedPersona.id);
      else await teamStore.runAllPersonas();
    } catch (err) {
      reportError(err, 'Bot check failed');
    }
  }

  async function handleStop() {
    const persona = selectedPersona;
    if (!persona || stopping) return;
    stopping = true;
    try {
      const stopped = await teamStore.stopPersona(persona.id);
      store.showToast(stopped ? `Stopped ${persona.name}` : `${persona.name} was not running`);
    } catch (err) {
      reportError(err, `Failed to stop ${persona.name}`);
    } finally {
      stopping = false;
    }
  }

  async function handleRetry() {
    await teamStore.refresh();
  }

  async function copyWorkspacePath(path: string) {
    try {
      if (window.clankers?.copyText) await window.clankers.copyText(path);
      else await navigator.clipboard.writeText(path);
      pathCopied = true;
      store.showToast('Workspace path copied', { variant: 'success' });
      if (pathCopiedTimer) clearTimeout(pathCopiedTimer);
      pathCopiedTimer = setTimeout(() => {
        pathCopiedTimer = null;
        pathCopied = false;
      }, 1600);
    } catch (err) {
      reportError(err, 'Could not copy the workspace path');
    }
  }

  function toggleTrigger() {
    triggerOpen = !triggerOpen;
    triggerError = null;
    if (triggerOpen) {
      requestAnimationFrame(() => document.getElementById('team-trigger-event')?.focus());
    }
  }

  function closeTrigger() {
    triggerOpen = false;
    triggerError = null;
    requestAnimationFrame(() => document.getElementById('team-trigger-toggle')?.focus());
  }

  async function fireTrigger(e: SubmitEvent) {
    e.preventDefault();
    const persona = selectedPersona;
    if (!persona || triggering) return;
    const event = triggerEvent.trim();
    if (!event) {
      triggerError = 'Describe the event to send.';
      return;
    }
    let payload: unknown = undefined;
    if (triggerPayload.trim()) {
      try {
        payload = JSON.parse(triggerPayload);
      } catch {
        triggerError = 'Payload must be valid JSON.';
        return;
      }
    }
    triggerError = null;
    triggering = true;
    try {
      const res = await teamStore.triggerPersona(persona.id, {
        event,
        source: triggerSource.trim() || 'manual',
        payload
      });
      const verb = { started: 'started', queued: 'queued', deduped: 'already queued' }[res.status];
      store.showToast(`Trigger ${verb} for ${persona.name}`, { variant: 'success' });
      triggerEvent = '';
      triggerPayload = '';
      closeTrigger();
    } catch (err) {
      triggerError = err instanceof Error && err.message ? err.message : 'Trigger failed';
    } finally {
      triggering = false;
    }
  }

  // Busy state lives in the store: a card action unmounts this panel when it switches to chat.
  async function runCardAction(card: TeamActionCard, mode: 'send' | 'edit' = 'send') {
    if (teamStore.startingCardId) return;
    teamStore.startingCardId = card.id;
    try {
      await store.startChatFromCard(card, mode);
    } catch (err) {
      reportError(err, `Failed to run ${card.refCode}`);
    } finally {
      teamStore.startingCardId = null;
    }
  }

  async function handleDismiss(card: TeamActionCard) {
    try {
      await teamStore.dismissCard(card.id);
    } catch (err) {
      reportError(err, `Failed to dismiss ${card.refCode}`);
    }
  }

  async function handleRestore(card: TeamActionCard) {
    try {
      await teamStore.restoreCard(card.id);
    } catch (err) {
      reportError(err, `Failed to restore ${card.refCode}`);
    }
  }

  function openStartedChat(card: TeamActionCard) {
    const chatId = card.startedChatId ?? card.chatId;
    if (!chatId || !store.chats.some((c) => c.id === chatId)) {
      store.showToast(`The chat for ${card.refCode} isn't on this machine`, { variant: 'error' });
      return;
    }
    void store.selectChat(chatId);
  }

  function cancelReset() {
    confirmingReset = false;
    requestAnimationFrame(() => document.getElementById('team-overflow-reset')?.focus());
  }

  async function confirmReset() {
    if (resetting) return;
    resetting = true;
    try {
      await teamStore.resetDemo();
      confirmingReset = false;
      store.showToast('Bots feed cleared', { variant: 'success' });
    } catch (err) {
      reportError(err, 'Failed to reset bots feed');
    } finally {
      resetting = false;
    }
  }

  async function handleSend() {
    const trimmed = draft.trim();
    if (!trimmed || sending) return;
    sending = true;
    draft = '';
    try {
      await teamStore.sendUserMessage(trimmed);
    } catch (err) {
      draft = trimmed;
      reportError(err, 'Message failed to send');
    } finally {
      sending = false;
    }
  }

  function handleComposerKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void handleSend();
    }
  }

  function projectLabel(card: TeamActionCard): { name: string; known: boolean } | null {
    if (!card.projectId) return null;
    const project = store.projects.find((p) => p.id === card.projectId);
    return project ? { name: project.name, known: true } : { name: card.projectId, known: false };
  }

  function agentLabel(card: TeamActionCard): string | null {
    if (!card.agentId) return null;
    return store.agents.find((a) => a.id === card.agentId)?.name ?? card.agentId;
  }

  /** Agent is excluded: it renders as the card's single provider pill in the top row. */
  function hasMeta(card: TeamActionCard): boolean {
    return Boolean(card.projectId || card.branch || card.useWorktree || card.model || card.url);
  }

  function triggerSummary(t: TeamTrigger): string {
    const event = t.event.length > 90 ? `${t.event.slice(0, 89)}…` : t.event;
    return `${t.source} · ${event}`;
  }

  // Leaving the builder unmounts the focused Back button; land on the feed heading instead of <body>.
  async function closeBuilder() {
    teamStore.closePersonaBuilder();
    await tick();
    document.getElementById('team-all-heading')?.focus();
  }
</script>

{#if showBuilder}
  <TeamPersonaBuilder
    canGoBack={teamStore.personas.length > 0}
    onBack={closeBuilder}
    onOpenManualForm={(draft) => (personaModal = { personaId: null, startNew: true, draft })}
  />
{:else}
<div class="team-panel">
  <div class="team-scroll" bind:this={scrollEl}>
    <div class="team-column" bind:this={columnEl}>
      {#if selectedPersona && selectedHealth}
        {@const persona = selectedPersona}
        <header class="persona-header bot-header" aria-labelledby="team-persona-heading">
          <div class="ph-main">
            <span class="ph-avatar persona-avatar" aria-hidden="true">
              <RobotAvatar
                avatar={persona.avatar}
                personaId={persona.id}
                name={persona.name}
                initials={persona.initials}
                accent={persona.accent}
                size={44}
                rounded="rounded"
              />
              <span class="ph-status" data-health={selectedHealth}></span>
            </span>
            <div class="ph-text">
              <div class="ph-title-row">
                <h1 id="team-persona-heading" class="ph-name">{persona.name}</h1>
                <span class="ph-role">{persona.role}</span>
                <span class="ph-health" data-health={selectedHealth}>
                  {selectedHealth === 'off' ? 'Paused' : PERSONA_HEALTH_LABELS[selectedHealth]}
                </span>
              </div>
              <div class="ph-chips">
                <span
                  class="ph-chip runtime"
                  data-runtime={persona.runtime}
                  title={personaRuntimeDescription(persona, store.agents)}
                >
                  {#if persona.runtime === 'llm'}
                    <Cloud size={12} aria-hidden="true" />
                  {:else}
                    <Bot size={12} aria-hidden="true" />
                  {/if}
                  <span class="sr-only">Runtime:</span>
                  {selectedAgentName}
                </span>
                <span class="ph-chip schedule-item" title={persona.lastRunAt ? `Last run ${absoluteTime(persona.lastRunAt)}` : 'Never run'}>
                  <Clock size={12} aria-hidden="true" />
                  <span class="sr-only">Schedule:</span>
                  {scheduleLine}
                </span>
                {#if persona.model}
                  <span class="ph-chip mono" title="Model">
                    <Cpu size={12} aria-hidden="true" />
                    <span class="sr-only">Model:</span>
                    {persona.model}
                  </span>
                {/if}
              </div>
            </div>
          </div>

          <div class="ph-actions">
            <button
              type="button"
              id="team-trigger-toggle"
              class="tool-btn"
              aria-expanded={triggerOpen}
              aria-controls="team-trigger-form"
              disabled={!persona.enabled}
              title={persona.enabled ? `Send a test event to ${persona.name}` : `${persona.name} is paused`}
              onclick={toggleTrigger}
            >
              <Zap size={12} aria-hidden="true" />
              <span>Trigger</span>
            </button>
            {#if selectedRunning}
              <button
                type="button"
                class="tool-btn danger"
                onclick={() => void handleStop()}
                disabled={stopping}
                aria-busy={stopping}
                aria-label={`Stop ${persona.name}'s current turn`}
              >
                <Square size={10} aria-hidden="true" />
                <span>{stopping ? 'Stopping…' : 'Stop'}</span>
              </button>
            {:else}
              <button
                type="button"
                class="tool-btn run-btn"
                onclick={() => void handleRunCheck()}
                disabled={!persona.enabled}
                aria-label={runCheckLabel}
                title={runCheckLabel}
              >
                <Play size={11} aria-hidden="true" />
                <span>Run</span>
              </button>
            {/if}
            <button
              type="button"
              class="tool-btn"
              class:warn={!persona.enabled}
              onclick={() => void toggleEnabled()}
              disabled={togglingEnabled}
              aria-busy={togglingEnabled}
              aria-pressed={!persona.enabled}
              aria-label={persona.enabled ? `Pause ${persona.name}` : `Resume ${persona.name}`}
              title={persona.enabled
                ? 'Pause: skip scheduled runs and Run Check'
                : 'Resume scheduled runs and Run Check'}
            >
              {#if persona.enabled}
                <Pause size={11} aria-hidden="true" />
                <span>Pause</span>
              {:else}
                <Play size={11} aria-hidden="true" />
                <span>Resume</span>
              {/if}
            </button>
            <button
              type="button"
              class="tool-btn"
              aria-haspopup="dialog"
              onclick={() => openEditor(persona.id)}
              aria-label={`Edit ${persona.name}`}
            >
              <Pencil size={12} aria-hidden="true" />
              <span>Edit</span>
            </button>
          </div>
        </header>

        <section class="scope-bar" aria-label={`${persona.name}'s workspace scope`}>
          <span class="scope-label">
            <FolderOpen size={13} aria-hidden="true" />
            Scope
          </span>
          <ul class="scope-chips" role="list">
            {#if persona.workspaceDir}
              <li>
                <button
                  type="button"
                  class="scope-chip path-chip"
                  onclick={() => void copyWorkspacePath(persona.workspaceDir)}
                  title={`${persona.workspaceDir} — click to copy`}
                  aria-label={`Copy workspace path ${persona.workspaceDir}`}
                >
                  <Folder size={12} aria-hidden="true" />
                  <span class="path-text">{shortenHomePath(persona.workspaceDir)}</span>
                  {#if pathCopied}
                    <Check size={11} aria-hidden="true" />
                  {:else}
                    <Copy size={11} aria-hidden="true" class="path-copy-icon" />
                  {/if}
                </button>
              </li>
            {/if}
            {#each persona.sources as source (source)}
              <li class="scope-chip" title={`Watches ${SOURCE_LABELS[source] ?? source}`}>
                {#if source === 'linear'}
                  <Ticket size={12} aria-hidden="true" />
                {:else if source === 'chats'}
                  <MessageSquare size={12} aria-hidden="true" />
                {:else}
                  <Zap size={12} aria-hidden="true" />
                {/if}
                <span class="sr-only">Source:</span>
                {SOURCE_LABELS[source] ?? source}
              </li>
            {:else}
              <li class="scope-chip muted">No sources</li>
            {/each}
            {#if !persona.enabled}
              <li class="scope-chip warn">
                <Pause size={11} aria-hidden="true" />
                Paused
              </li>
            {/if}
          </ul>
          <button
            type="button"
            class="scope-configure"
            aria-haspopup="dialog"
            onclick={() => openEditor(persona.id)}
            aria-label={`Configure ${persona.name}'s scope`}
          >
            <SlidersHorizontal size={12} aria-hidden="true" />
            <span>Configure</span>
          </button>
        </section>

        <dl class="stats" aria-label={`${persona.name} at a glance`}>
          <div class="stat">
            <dt>Pending</dt>
            <dd>{pendingTotal}<small>{pendingTotal === 1 ? 'suggestion' : 'suggestions'}</small></dd>
          </div>
          <div class="stat">
            <dt>Messages</dt>
            <dd>{botMessageCount}</dd>
          </div>
          <div class="stat">
            <dt>Schedule</dt>
            <dd>
              {#if scheduleInterval}
                {scheduleInterval}<small>interval</small>
              {:else}
                Manual<small>{persona.runtime === 'llm' ? 'run check' : 'triggers'}</small>
              {/if}
            </dd>
          </div>
          <div class="stat">
            <dt>Last run</dt>
            <dd title={persona.lastRunAt ? absoluteTime(persona.lastRunAt) : undefined}>
              {#if selectedRunning}
                Now<small>running</small>
              {:else if lastRunAge}
                {lastRunAge}{#if lastRunAge !== 'just now'}<small>ago</small>{/if}
              {:else}
                Never
              {/if}
            </dd>
          </div>
        </dl>

        {#if triggerOpen}
          <!-- Escape is delegated from the form's own controls. -->
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <form
            id="team-trigger-form"
            class="trigger-form"
            aria-label={`Trigger ${persona.name}`}
            onsubmit={(e) => void fireTrigger(e)}
            onkeydown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closeTrigger();
              }
            }}
          >
            {#if triggerError}
              <p class="form-err" role="alert">{triggerError}</p>
            {/if}
            <div class="trigger-field">
              <label for="team-trigger-event">Event</label>
              <textarea
                id="team-trigger-event"
                rows="2"
                bind:value={triggerEvent}
                placeholder="e.g. New PR #42 opened by Sam: “Fix flaky login test”"
                maxlength="4000"
              ></textarea>
            </div>
            <div class="trigger-row">
              <div class="trigger-field narrow">
                <label for="team-trigger-source">Source</label>
                <input id="team-trigger-source" type="text" bind:value={triggerSource} maxlength="64" />
              </div>
              <div class="trigger-field">
                <label for="team-trigger-payload">Payload <span class="optional">JSON, optional</span></label>
                <input
                  id="team-trigger-payload"
                  type="text"
                  bind:value={triggerPayload}
                  placeholder={'{"pr": 42}'}
                  spellcheck="false"
                />
              </div>
            </div>
            <div class="trigger-actions">
              <button type="button" class="card-btn ghost" onclick={closeTrigger}>Cancel</button>
              <button
                type="submit"
                class="card-btn primary"
                disabled={triggering || !triggerEvent.trim()}
                aria-busy={triggering}
              >
                <Zap size={11} aria-hidden="true" />
                <span>{triggering ? 'Sending…' : 'Fire trigger'}</span>
              </button>
            </div>
          </form>
        {/if}

        {#if persona.lastError}
          <div class="error-banner" role="alert">
            <AlertTriangle size={14} aria-hidden="true" />
            <div class="banner-text">
              <strong>Last run failed</strong>
              <span>{persona.lastError}</span>
            </div>
          </div>
        {/if}

        {#if recentRuns.length > 0}
          <section class="runs-section" aria-labelledby="team-runs-heading">
            <h2 id="team-runs-heading" class="sec-h">
              <button
                type="button"
                class="runs-toggle"
                aria-expanded={runsOpen}
                aria-controls={runsOpen ? 'team-runs-list' : undefined}
                onclick={() => (runsOpen = !runsOpen)}
              >
                <ChevronRight size={12} aria-hidden="true" class="runs-chevron" />
                <span>Recent runs</span>
                <span class="sec-count">{recentRuns.length}</span>
                {#if activeRun}
                  <span class="run-status" data-status={activeRun.status}>
                    {TRIGGER_STATUS_LABELS[activeRun.status]}
                  </span>
                {:else if failedRunCount > 0}
                  <span class="run-status" data-status="failed">{failedRunCount} failed</span>
                {/if}
              </button>
              <span class="sec-rule" aria-hidden="true"></span>
            </h2>
            {#if runsOpen}
              <ul id="team-runs-list" class="runs-list" role="list">
                {#each recentRuns as run (run.id)}
                  {@const at = runTimestamp(run)}
                  <li class="run-row" data-status={run.status}>
                    <div class="run-main">
                      <span class="run-status" data-status={run.status}>{TRIGGER_STATUS_LABELS[run.status]}</span>
                      <span class="run-summary" title={run.event}>{triggerSummary(run)}</span>
                      <time class="run-time" datetime={at} title={absoluteTime(at)}>{formatAgo(at, nowMs)}</time>
                    </div>
                    {#if run.error}
                      <p class="run-error">{run.error}</p>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/if}
      {:else}
        <header class="persona-header" aria-labelledby="team-all-heading">
          <div class="ph-main">
            <span class="ph-avatar team-avatar" aria-hidden="true">
              <Bot size={20} />
            </span>
            <div class="ph-text">
              <div class="ph-title-row">
                <h1 id="team-all-heading" class="ph-name" tabindex="-1">All Bots</h1>
              </div>
              <p class="ph-sub">
                {teamStore.personas.length}
                {teamStore.personas.length === 1 ? 'bot' : 'bots'}
                {#if pendingTotal > 0}· {pendingTotal} pending{/if}
              </p>
            </div>
          </div>
          <div class="ph-actions">
            <button
              type="button"
              class="conn-pill"
              data-tone={connectionTone}
              onclick={openBrainSettings}
              aria-label={`Bots brain: ${connectionLabel}, ${connectionStatusText}. Open Cloud Brain settings`}
              title={isRemote && teamStore.brainConfig.remoteUrl
                ? `${teamStore.brainConfig.remoteUrl} · ${connectionStatusText}`
                : `Bots run on this Mac · ${connectionStatusText}`}
            >
              <span class="conn-dot" class:pulse={teamStore.connectionStatus === 'connecting'} aria-hidden="true"
              ></span>
              {#if isRemote}
                <Cloud size={12} aria-hidden="true" />
              {:else}
                <Laptop size={12} aria-hidden="true" />
              {/if}
              <span>{connectionLabel}</span>
            </button>
            <button
              type="button"
              class="tool-btn"
              onclick={() => teamStore.openPersonaBuilder()}
              title="Create a new bot in chat"
            >
              <UserPlus size={12} aria-hidden="true" />
              <span>New bot</span>
            </button>
            <button
              type="button"
              class="tool-btn run-btn"
              onclick={() => void handleRunCheck()}
              disabled={teamStore.isAnyRunning || teamStore.personas.length === 0}
              aria-busy={teamStore.isAnyRunning}
              aria-label={teamStore.isAnyRunning ? 'Checking…' : runCheckLabel}
              title={runCheckLabel}
            >
              {#if teamStore.isAnyRunning}
                <span class="spinner" aria-hidden="true"></span>
                <span>Checking…</span>
              {:else}
                <Play size={11} aria-hidden="true" />
                <span>Run Check</span>
              {/if}
            </button>
            <button
              type="button"
              class="tool-btn icon-only"
              onclick={() => (personaModal = { personaId: null, startNew: false })}
              aria-haspopup="dialog"
              aria-label="Manage bots"
              title="Manage bots"
            >
              <SlidersHorizontal size={13} aria-hidden="true" />
            </button>
            <button
              type="button"
              id="team-overflow-reset"
              class="tool-btn icon-only subtle"
              aria-expanded={confirmingReset}
              aria-controls="team-reset-confirm"
              onclick={() => (confirmingReset ? cancelReset() : (confirmingReset = true))}
              aria-label="Reset bots feed…"
              title="Reset bots feed…"
            >
              <RotateCcw size={12} aria-hidden="true" />
            </button>
          </div>
        </header>

        {#if teamStore.personas.length > 0}
          <dl class="stats" aria-label="All bots at a glance">
            <div class="stat">
              <dt>Bots</dt>
              <dd>{teamStore.personas.length}<small>{enabledCount} active</small></dd>
            </div>
            <div class="stat">
              <dt>Running</dt>
              <dd>{runningPersonas.length}</dd>
            </div>
            <div class="stat">
              <dt>Pending</dt>
              <dd>{pendingTotal}<small>{pendingTotal === 1 ? 'suggestion' : 'suggestions'}</small></dd>
            </div>
            <div class="stat">
              <dt>Brain</dt>
              <dd class="stat-brain" data-tone={connectionTone}>
                {connectionLabel}<small>{connectionStatusText}</small>
              </dd>
            </div>
          </dl>
        {/if}

        {#if confirmingReset}
          <div
            id="team-reset-confirm"
            class="reset-confirm"
            role="group"
            aria-labelledby="team-reset-title"
            aria-describedby="team-reset-desc"
          >
            <AlertTriangle size={14} aria-hidden="true" />
            <div class="banner-text">
              <strong id="team-reset-title">Reset the bots feed?</strong>
              <span id="team-reset-desc">
                This permanently deletes all bot messages and action cards. Your bots and their
                settings are kept. This can't be undone.
              </span>
            </div>
            <div class="reset-actions">
              <button
                type="button"
                class="card-btn ghost"
                bind:this={resetCancelBtn}
                disabled={resetting}
                onclick={cancelReset}
              >
                Cancel
              </button>
              <button
                type="button"
                class="card-btn danger"
                disabled={resetting}
                aria-busy={resetting}
                onclick={() => void confirmReset()}
              >
                {resetting ? 'Deleting…' : 'Delete all messages'}
              </button>
            </div>
          </div>
        {/if}
      {/if}

      {#if teamStore.connectionStatus === 'error'}
        <div class="error-banner" role="alert">
          <AlertTriangle size={14} aria-hidden="true" />
          <div class="banner-text">
            <strong>{isRemote ? 'Cloud Brain unreachable' : 'Bots brain offline'}</strong>
            <span>{teamStore.connectionError || 'The bots backend did not respond.'}</span>
          </div>
          <button
            type="button"
            class="banner-btn"
            onclick={() => void handleRetry()}
            disabled={teamStore.isLoading}
            aria-busy={teamStore.isLoading}
          >
            <RefreshCw size={11} aria-hidden="true" class={teamStore.isLoading ? 'spin' : ''} />
            <span>{teamStore.isLoading ? 'Retrying…' : 'Retry'}</span>
          </button>
        </div>
      {/if}

      <h2 id="team-feed-heading" class="sec-h">
        <span>{selectedPersona ? 'Activity' : 'All activity'}</span>
        <span class="sec-count">{feedMessageCount}</span>
        <span class="sec-rule" aria-hidden="true"></span>
        {#if firstPendingCardId}
          <button
            type="button"
            class="sec-link"
            onclick={jumpToPending}
            aria-label={`Jump to the first of ${pendingTotal} pending ${pendingTotal === 1 ? 'suggestion' : 'suggestions'}`}
          >
            <span class="sec-link-dot" aria-hidden="true"></span>
            <span>{pendingTotal} pending</span>
            <ArrowDown size={11} aria-hidden="true" />
          </button>
        {/if}
      </h2>

      <div
        class="team-feed"
        role="log"
        aria-label={selectedPersona ? `Messages from ${selectedPersona.name}` : 'Bot messages'}
        aria-busy={teamStore.isLoading}
      >
        {#if teamStore.isLoading && teamStore.filteredMessages.length === 0}
          <div class="feed-empty" aria-hidden="true">
            <div class="skeleton-row"><span class="sk-avatar"></span><span class="sk-lines"></span></div>
            <div class="skeleton-row"><span class="sk-avatar"></span><span class="sk-lines"></span></div>
          </div>
        {:else if teamStore.filteredMessages.length === 0}
          <div class="feed-empty">
            <p class="empty-title">
              {selectedPersona ? `No messages from ${selectedPersona.name} yet` : 'Your bots are quiet'}
            </p>
            <p class="empty-hint">
              {selectedPersona && selectedPersona.runtime !== 'llm'
                ? 'Fire a trigger or run a check to wake this bot up.'
                : 'Run a check to have your bots scan Linear and recent chats.'}
            </p>
          </div>
        {/if}

        {#each teamStore.filteredMessages as msg, i (msg.id)}
          {#if showDaySeparator(teamStore.filteredMessages, i)}
            <div class="day-separator" role="separator" aria-label={formatDayLabel(msg.createdAt, nowMs)}>
              <span aria-hidden="true">{formatDayLabel(msg.createdAt, nowMs)}</span>
            </div>
          {/if}
          {#if msg.authorKind === 'user'}
            <div class="feed-row user-row">
              <div class="user-bubble">
                <div class="msg-meta user-meta">
                  <span class="msg-author">You</span>
                  <span class="msg-time">{msg.timestamp}</span>
                </div>
                <p class="msg-text">{msg.text}</p>
              </div>
            </div>
          {:else}
            {@const persona = teamStore.getPersona(msg.personaId)}
            {@const authorName = persona?.name ?? 'Bot'}
            <article
              class="feed-row persona-row"
              aria-label={`Message from ${authorName}${persona ? `, ${persona.role}` : ''}`}
            >
              <div class="avatar-wrap" aria-hidden="true">
                {#if persona}
                  <RobotAvatar
                    avatar={persona.avatar}
                    personaId={persona.id}
                    name={persona.name}
                    initials={persona.initials}
                    accent={persona.accent}
                    size={26}
                    rounded="rounded"
                  />
                {:else}
                  <span class="avatar" style:background="var(--bg-surface-active)">··</span>
                {/if}
                {#if persona}
                  <span
                    class="status-dot"
                    data-health={personaHealth(persona, teamStore.isPersonaRunning(persona.id))}
                  ></span>
                {/if}
              </div>

              <div class="msg-body">
                <div class="msg-meta">
                  {#if persona && !selectedPersona}
                    <button
                      type="button"
                      class="msg-author author-link"
                      onclick={() => store.openTeam(persona.id)}
                      aria-label={`Show only ${persona.name}'s messages`}
                    >
                      {authorName}
                    </button>
                  {:else}
                    <span class="msg-author">{authorName}</span>
                  {/if}
                  {#if persona}
                    <span class="role-badge">{persona.role}</span>
                  {/if}
                  <span class="msg-time">{msg.timestamp}</span>
                </div>

                {#if msg.text}
                  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                  <div class="msg-text md-content selectable" onclick={handleMarkdownClick}>
                    {@html renderMarkdown(msg.text)}
                  </div>
                {/if}

                {#if msg.actionCard}
                  {@render actionCard(msg.actionCard)}
                {/if}
              </div>
            </article>
          {/if}
        {/each}

        {#if teamPermissions.length > 0}
          <section class="perm-section" aria-label="Bot approvals waiting for you">
            <h2 class="sec-h perm-heading">
              <ShieldCheck size={12} aria-hidden="true" />
              <span>Waiting for your approval</span>
              <span class="sec-count">{teamPermissions.length}</span>
              <span class="sec-rule" aria-hidden="true"></span>
            </h2>
            {#each teamPermissions as permission (permission.id)}
              {@const owner = teamStore.getPersona(permission.chat_id.slice('team:'.length))}
              {#if owner && !selectedPersona}
                <p class="perm-owner">{owner.name} is asking:</p>
              {/if}
              <PermissionCard {permission} />
            {/each}
          </section>
        {/if}
      </div>
    </div>
  </div>

  <div class="team-bottom">
    <span class="sr-only" aria-live="polite" aria-atomic="true">
      {newCount > 0 ? `${newCount} new ${newCount === 1 ? 'message' : 'messages'}` : ''}
    </span>
    {#if !pinned && newCount > 0}
      <button type="button" class="jump-pill" onclick={jumpToLatest}>
        <ArrowDown size={12} aria-hidden="true" />
        <span>{newCount} new · Jump to latest</span>
      </button>
    {:else if showJumpPill}
      <button type="button" class="jump-pill quiet" onclick={jumpToLatest} aria-label="Jump to latest message">
        <ArrowDown size={12} aria-hidden="true" />
      </button>
    {/if}
    <div class="team-column">
      <div class="activity-row" class:active={Boolean(activityText || triggerActivity)} aria-live="polite" role="status">
        {#if activityText}
          {#if activityPersona}
            <RobotAvatar
              avatar={activityPersona.avatar}
              personaId={activityPersona.id}
              name={activityPersona.name}
              initials={activityPersona.initials}
              accent={activityPersona.accent}
              size={18}
              rounded="rounded"
            />
          {:else}
            <span class="activity-avatar" style:background="var(--accent-color)" aria-hidden="true">··</span>
          {/if}
          <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
          <span class="activity-text">{activityText}</span>
        {:else if triggerActivity}
          <span class="trigger-activity" data-status={triggerActivity.status}>
            <Zap size={11} aria-hidden="true" />
            <span>
              {#if triggerActivityPersona && !selectedPersona}{triggerActivityPersona.name} · {/if}{triggerSummary(triggerActivity)}
            </span>
            <span class="trigger-status">{TRIGGER_STATUS_LABELS[triggerActivity.status]}</span>
          </span>
        {/if}
      </div>

      <form
        class="team-composer"
        onsubmit={(e) => {
          e.preventDefault();
          void handleSend();
        }}
      >
        <label for="team-composer-input" class="sr-only">
          {selectedPersona ? `Message ${selectedPersona.name}` : 'Message your bots'}
        </label>
        <textarea
          id="team-composer-input"
          rows="1"
          placeholder={composerPlaceholder}
          aria-describedby="team-composer-hint"
          bind:value={draft}
          onkeydown={handleComposerKeydown}
        ></textarea>
        <span id="team-composer-hint" class="sr-only">Press Enter to send, Shift+Enter for a new line.</span>
        <button
          type="submit"
          class="send-btn"
          disabled={draft.trim().length === 0 || sending}
          aria-busy={sending}
          aria-label={selectedPersona ? `Send message to ${selectedPersona.name}` : 'Send message to bots'}
          title="Send (Enter)"
        >
          <Send size={13} aria-hidden="true" />
        </button>
      </form>
    </div>
  </div>
</div>
{/if}

{#snippet actionCard(card: TeamActionCard)}
  {@const project = projectLabel(card)}
  {@const agent = agentLabel(card)}
  {@const host = card.actionType === 'open_url' ? urlHost(card.url) : null}
  {@const busy = teamStore.startingCardId === card.id}
  {#if card.status === 'dismissed'}
    <div class="action-card dismissed" role="group" aria-label={`Dismissed suggestion ${card.refCode}`}>
      <span class="dismissed-label">
        <span class="card-ref muted">{card.refCode}</span>
        <span class="dismissed-title">{card.title}</span>
        <span>· Dismissed</span>
      </span>
      <button
        type="button"
        class="undo-btn"
        onclick={() => void handleRestore(card)}
        aria-label={`Undo dismiss for ${card.refCode}`}
      >
        Undo
      </button>
    </div>
  {:else}
    <div
      id={`team-card-${card.id}`}
      class="action-card"
      class:pending={card.status === 'pending'}
      class:started={card.status === 'started'}
      class:approved={card.status === 'approved'}
      tabindex="-1"
      role="group"
      aria-label={`${KIND_LABELS[card.kind]} suggestion ${card.refCode}: ${card.title}`}
    >
      <div class="card-top">
        {#if card.status === 'approved' || card.status === 'started'}
          <span class="kind-badge status-done">
            <CheckCircle2 size={10} aria-hidden="true" />
            <span>
              {card.status === 'approved'
                ? 'Approved'
                : card.actionType === 'open_url'
                  ? 'Opened'
                  : 'Chat started'}
            </span>
          </span>
        {:else}
          <span class="kind-badge" data-kind={card.kind}>
            {#if card.kind === 'qa'}
              <ShieldCheck size={10} aria-hidden="true" />
            {:else if card.kind === 'pr'}
              <GitPullRequest size={10} aria-hidden="true" />
            {:else if card.kind === 'chat'}
              <MessageSquare size={10} aria-hidden="true" />
            {:else}
              <Ticket size={10} aria-hidden="true" />
            {/if}
            <span>{KIND_LABELS[card.kind]}</span>
          </span>
        {/if}
        <span class="card-ref">{card.refCode}</span>
        {#if agent}
          <span class="meta-chip provider-chip" title={card.model ? `Agent · ${card.model}` : 'Agent'}>
            <Bot size={11} aria-hidden="true" />
            <span class="sr-only">Agent:</span>
            {agent}
          </span>
        {/if}
      </div>

      <div class="card-title">{card.title}</div>
      {#if card.summary}
        <p class="card-summary">{card.summary}</p>
      {/if}

      {#if hasMeta(card)}
        <ul class="card-meta" aria-label="Chat setup">
          {#if project}
            <li
              class="meta-item"
              class:unknown={!project.known}
              title={project.known ? 'Repo' : 'This repo is not on this machine; your default will be used'}
            >
              <Folder size={11} aria-hidden="true" />
              <span class="sr-only">Repo:</span>
              {project.name}
            </li>
          {/if}
          {#if card.branch}
            <li class="meta-item mono" title="Branch">
              <GitBranch size={11} aria-hidden="true" />
              <span class="sr-only">Branch:</span>
              {card.branch}
            </li>
          {/if}
          {#if card.useWorktree}
            <li class="meta-item" title="Runs in a new git worktree">
              <GitFork size={11} aria-hidden="true" />
              Worktree
            </li>
          {/if}
          {#if card.model}
            <li class="meta-item mono" title="Model">
              <Cpu size={11} aria-hidden="true" />
              <span class="sr-only">Model:</span>
              {card.model}
            </li>
          {/if}
          {#if host}
            <li class="meta-item" title={card.url ?? ''}>
              <ExternalLink size={11} aria-hidden="true" />
              {host}
            </li>
          {/if}
        </ul>
      {/if}

      {#if card.tags.length > 0}
        <ul class="card-tags" aria-label="Tags">
          {#each card.tags as tag, i (`${tag}-${i}`)}
            <li class="card-tag">#{tag}</li>
          {/each}
        </ul>
      {/if}

      {#if card.actionType === 'start_chat' && card.status === 'pending' && card.suggestedPrompt.trim()}
        <details class="card-prompt">
          <summary>Prompt</summary>
          <p>{card.suggestedPrompt}</p>
        </details>
      {/if}

      {#if card.status === 'started' && (card.startedChatId ?? card.chatId)}
        <div class="card-actions">
          <button
            type="button"
            class="card-btn secondary"
            onclick={() => openStartedChat(card)}
            aria-label={`Open chat for ${card.refCode}`}
          >
            <span>Open Chat</span>
            <ArrowUpRight size={12} aria-hidden="true" />
          </button>
        </div>
      {:else if card.status !== 'approved' && card.status !== 'started'}
        <div class="card-actions">
          <button
            type="button"
            class="card-btn primary"
            disabled={teamStore.startingCardId !== null}
            aria-busy={busy}
            onclick={() => void runCardAction(card, 'send')}
            aria-label={`${cardActionLabel(card)}: ${card.refCode} ${card.title}`}
          >
            {#if card.actionType === 'open_url'}
              <ExternalLink size={11} aria-hidden="true" />
            {:else if card.actionType === 'confirm'}
              <Check size={12} aria-hidden="true" />
            {:else if card.actionType === 'open_chat'}
              <ArrowUpRight size={12} aria-hidden="true" />
            {:else}
              <Play size={11} aria-hidden="true" />
            {/if}
            <span>{busy ? 'Working…' : cardActionLabel(card)}</span>
          </button>

          <div class="card-secondary">
            {#if card.actionType === 'start_chat'}
              <button
                type="button"
                class="card-btn secondary"
                disabled={teamStore.startingCardId !== null}
                onclick={() => void runCardAction(card, 'edit')}
                aria-label={`Edit prompt before starting ${card.refCode}`}
              >
                <Pencil size={11} aria-hidden="true" />
                <span>Edit prompt</span>
              </button>
            {/if}

            <button
              type="button"
              class="card-btn ghost"
              disabled={busy}
              onclick={() => void handleDismiss(card)}
              aria-label={`Dismiss ${card.refCode}`}
            >
              <X size={12} aria-hidden="true" />
              <span>Dismiss</span>
            </button>
          </div>
        </div>
      {/if}
    </div>
  {/if}
{/snippet}

{#if personaModal}
  <TeamPersonaModal
    initialPersonaId={personaModal.personaId ?? selectedPersona?.id ?? null}
    startNew={personaModal.startNew}
    initialDraft={personaModal.draft ?? null}
    onCreated={(created) => {
      personaModal = null;
      store.openTeam(created.id);
    }}
    onClose={() => (personaModal = null)}
  />
{/if}

<style>
  .team-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    min-width: 0;
    flex: 1;
    background: var(--bg-chat);
  }

  .team-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    container-type: inline-size;
  }

  .team-column {
    width: 100%;
    max-width: 820px;
    margin: 0 auto;
    padding: 0 28px;
    box-sizing: border-box;
  }

  .team-scroll .team-column {
    padding-top: 28px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  /* --- Persona header ------------------------------------------------------ */

  .persona-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 14px 16px;
    flex-wrap: wrap;
  }

  .ph-main {
    display: flex;
    align-items: flex-start;
    gap: 14px;
    min-width: 0;
    flex: 1 1 320px;
  }

  .ph-avatar {
    position: relative;
    width: 44px;
    height: 44px;
    border-radius: 12px;
    flex-shrink: 0;
    color: #ffffff;
    font-size: 14px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .ph-avatar.team-avatar {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    box-sizing: border-box;
  }

  .ph-status,
  .status-dot {
    --health: var(--success);
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: var(--health);
    border: 2.5px solid var(--bg-chat);
    box-sizing: border-box;
  }

  .status-dot {
    right: -2px;
    bottom: -2px;
    width: 10px;
    height: 10px;
    border-width: 2px;
  }

  [data-health='idle'] {
    --health: var(--warning);
  }

  [data-health='off'] {
    --health: var(--text-muted);
  }

  [data-health='error'] {
    --health: var(--danger);
  }

  [data-health='running'] {
    --health: var(--accent-color);
  }

  .ph-status[data-health='running'],
  .status-dot[data-health='running'] {
    animation: dot-pulse 1.2s ease-in-out infinite;
  }

  .ph-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 1px;
  }

  .ph-title-row {
    display: flex;
    align-items: baseline;
    gap: 6px 10px;
    flex-wrap: wrap;
  }

  .ph-name {
    margin: 0;
    font-size: 20px;
    font-weight: 600;
    letter-spacing: -0.02em;
    line-height: 1.25;
    color: var(--text-strong);
    outline: none;
  }

  .ph-role {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .ph-sub {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .ph-health {
    --tone: var(--success);
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 14%, transparent);
  }

  .ph-health::before {
    content: '';
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: currentColor;
  }

  .ph-health[data-health='running'] {
    --tone: var(--accent-text);
  }

  .ph-health[data-health='idle'] {
    --tone: var(--warning);
  }

  .ph-health[data-health='off'] {
    --tone: var(--text-muted);
  }

  .ph-health[data-health='error'] {
    --tone: var(--danger);
  }

  .ph-chips {
    display: flex;
    align-items: center;
    gap: 4px 14px;
    flex-wrap: wrap;
    min-width: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .ph-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ph-chip.mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .ph-chip.runtime {
    color: var(--text-secondary);
  }

  .ph-chip.runtime[data-runtime='acp'] :global(svg) {
    color: var(--accent-text);
  }

  .ph-chip.runtime[data-runtime='cursor'] :global(svg) {
    color: var(--warning);
  }

  .ph-actions {
    display: inline-flex;
    flex-wrap: wrap;
    min-width: 0;
    max-width: 100%;
    align-items: center;
    gap: 6px;
  }

  .meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    height: 21px;
    padding: 0 7px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    box-sizing: border-box;
  }

  /* --- Scope bar ----------------------------------------------------------- */

  .scope-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 44px;
    padding: 8px 8px 8px 12px;
    margin-top: 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 11px;
    background: var(--glass-card-bg);
    box-sizing: border-box;
  }

  .scope-label {
    flex-shrink: 0;
    align-self: flex-start;
    height: 26px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .scope-chips {
    list-style: none;
    margin: 0;
    padding: 0;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .scope-chips > li {
    display: flex;
    min-width: 0;
  }

  .scope-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
    height: 26px;
    padding: 0 9px 0 8px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12px;
    white-space: nowrap;
    box-sizing: border-box;
  }

  .scope-chip :global(svg) {
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .scope-chip.muted {
    color: var(--text-muted);
    border-style: dashed;
    background: transparent;
  }

  .scope-chip.warn {
    color: var(--warning);
    border-color: var(--warning-border);
    background: var(--warning-soft);
  }

  .scope-chip.warn :global(svg) {
    color: currentColor;
  }

  .scope-configure {
    flex-shrink: 0;
    align-self: flex-start;
    height: 26px;
    padding: 0 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-muted);
    font-size: 12px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .scope-configure:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  /* --- Stats strip --------------------------------------------------------- */

  .stats {
    margin: 0;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 1px;
    border-radius: 11px;
    overflow: hidden;
    border: 1px solid var(--border-subtle);
    background: var(--border-subtle);
  }

  .stat {
    min-width: 0;
    padding: 12px 14px;
    background: var(--bg-chat);
  }

  .stat dt {
    font-size: 11px;
    color: var(--text-muted);
  }

  .stat dd {
    margin: 2px 0 0;
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-strong);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .stat dd small {
    margin-left: 5px;
    font-size: 11.5px;
    font-weight: 500;
    letter-spacing: 0;
    color: var(--text-muted);
  }

  .stat-brain {
    --tone: var(--success);
  }

  .stat-brain[data-tone='warn'] {
    --tone: var(--warning);
  }

  .stat-brain[data-tone='bad'] {
    --tone: var(--danger);
  }

  .stat-brain small {
    color: var(--tone);
  }

  @container (max-width: 560px) {
    .stats {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .scope-bar {
      flex-wrap: wrap;
    }
  }

  /* --- Section headers ----------------------------------------------------- */

  .sec-h {
    margin: 10px 0 0;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .sec-count {
    color: var(--text-muted);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .sec-rule {
    flex: 1;
    height: 1px;
    background: var(--border-subtle);
  }

  .sec-link {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 7px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--accent-text);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .sec-link:hover {
    background: var(--accent-soft);
  }

  .sec-link-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-color);
  }

  .path-chip {
    cursor: pointer;
    max-width: 320px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    transition: background-color 120ms ease, border-color 120ms ease;
  }

  .path-chip:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .path-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .path-chip :global(.path-copy-icon) {
    flex-shrink: 0;
    opacity: 0;
    transition: opacity 120ms ease;
  }

  .path-chip:hover :global(.path-copy-icon),
  .path-chip:focus-visible :global(.path-copy-icon) {
    opacity: 1;
  }

  .schedule-item {
    font-variant-numeric: tabular-nums;
  }

  /* --- Reset confirmation ------------------------------------------------- */

  .reset-confirm {
    padding: 10px 11px;
    border-radius: 9px;
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
    display: flex;
    align-items: flex-start;
    gap: 8px;
    flex-wrap: wrap;
  }

  .reset-actions {
    display: flex;
    gap: 6px;
    margin-left: auto;
    align-self: center;
  }

  /* --- Recent runs -------------------------------------------------------- */

  .runs-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .runs-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: -4px;
    padding: 2px 4px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
    text-align: left;
  }

  .runs-toggle:hover {
    color: var(--text-strong);
  }

  .runs-toggle :global(.runs-chevron) {
    flex-shrink: 0;
    transition: transform 120ms ease;
  }

  .runs-toggle[aria-expanded='true'] :global(.runs-chevron) {
    transform: rotate(90deg);
  }

  .runs-list {
    list-style: none;
    margin: 0;
    padding: 2px 12px 8px;
    border: 1px solid var(--border-subtle);
    border-radius: 11px;
    background: var(--glass-card-bg);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .run-row {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding-top: 6px;
  }

  .run-row + .run-row {
    border-top: 1px solid var(--border-subtle);
  }

  .run-main {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    font-size: 11.5px;
  }

  .run-status {
    --tone: var(--accent-text);
    flex-shrink: 0;
    font-size: 10.5px;
    font-weight: 600;
    padding: 0 6px;
    border-radius: 999px;
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 14%, transparent);
  }

  .run-status[data-status='done'] {
    --tone: var(--success);
  }

  .run-status[data-status='failed'] {
    --tone: var(--danger);
  }

  .run-status[data-status='queued'] {
    --tone: var(--warning);
  }

  .run-summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-primary);
  }

  .run-time {
    flex-shrink: 0;
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .run-error {
    margin: 0;
    font-size: 11px;
    line-height: 1.4;
    color: var(--danger);
    white-space: pre-wrap;
    word-break: break-word;
  }

  /* --- Day separators & jump pill ---------------------------------------- */

  .day-separator {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .day-separator::before,
  .day-separator::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--border-subtle);
  }

  .jump-pill {
    position: absolute;
    left: 50%;
    bottom: calc(100% + 10px);
    transform: translateX(-50%);
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-strong);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.18);
  }

  .jump-pill.quiet {
    width: 28px;
    padding: 0;
    justify-content: center;
  }

  .jump-pill:hover {
    background: var(--bg-surface-hover);
  }

  /* --- Trigger form -------------------------------------------------------- */

  .trigger-form {
    padding: 12px;
    border-radius: 10px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.12);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .trigger-row {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 10px;
  }

  .trigger-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .trigger-field label {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .optional {
    font-weight: 400;
    color: var(--text-muted);
  }

  .trigger-field input,
  .trigger-field textarea {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 9px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: 12.5px;
    line-height: 1.4;
    resize: vertical;
  }

  .trigger-field input#team-trigger-payload {
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .trigger-field input:focus,
  .trigger-field textarea:focus {
    outline: none;
    border-color: var(--accent-border);
  }

  .trigger-field input:focus-visible,
  .trigger-field textarea:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .trigger-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .form-err {
    margin: 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 12px;
  }

  /* --- Banners ------------------------------------------------------------- */

  .error-banner {
    padding: 9px 11px;
    border-radius: 9px;
    border: 1px solid var(--danger-border);
    background: var(--danger-soft);
    color: var(--danger);
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }

  .banner-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 12px;
    line-height: 1.4;
  }

  .banner-text strong {
    font-weight: 600;
  }

  .banner-text span {
    color: var(--text-secondary);
    word-break: break-word;
    white-space: pre-wrap;
  }

  /* --- Feed ---------------------------------------------------------------- */

  .team-feed {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding: 4px 0 16px;
  }

  .author-link {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
    border-radius: 3px;
  }

  .author-link:hover {
    text-decoration: underline;
  }

  .card-meta {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 2px 10px;
    flex-wrap: wrap;
  }

  .meta-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta-item.mono {
    font-family: var(--font-mono);
    font-size: 10.5px;
  }

  .meta-item.unknown {
    font-style: italic;
  }

  .card-prompt {
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .card-prompt summary {
    padding: 4px 9px;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    cursor: pointer;
    border-radius: 7px;
  }

  .card-prompt p {
    margin: 0;
    padding: 2px 9px 8px;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 180px;
    overflow-y: auto;
  }

  .action-card.approved {
    border-color: var(--success-border);
  }

  .dismissed-title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 360px;
  }

  .perm-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 4px;
  }

  .perm-heading {
    color: var(--warning);
  }

  .perm-owner {
    margin: 0 0 -4px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  /* --- Bottom: activity + composer ---------------------------------------- */

  .team-bottom {
    position: relative;
    flex-shrink: 0;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    padding-bottom: 12px;
  }

  .activity-row {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .activity-row.active {
    padding: 8px 0 0;
  }

  .trigger-activity {
    --tone: var(--accent-text);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--text-secondary);
  }

  .trigger-activity :global(svg) {
    color: var(--tone);
    flex-shrink: 0;
  }

  .trigger-activity > span:first-of-type {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .trigger-activity[data-status='done'] {
    --tone: var(--success);
  }

  .trigger-activity[data-status='failed'] {
    --tone: var(--danger);
  }

  .trigger-status {
    flex-shrink: 0;
    font-size: 10.5px;
    font-weight: 600;
    padding: 0 6px;
    border-radius: 999px;
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 14%, transparent);
  }

  .team-composer {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding-top: 10px;
  }

  .tool-btn.danger {
    color: var(--danger);
    border-color: var(--danger-border);
  }

  .tool-btn.danger:hover:not(:disabled) {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .tool-btn:disabled {
    opacity: 0.55;
  }

  .conn-pill {
    --tone: var(--success);
    height: 28px;
    padding: 0 9px 0 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--glass-card-bg);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .conn-pill[data-tone='warn'] {
    --tone: var(--warning);
  }

  .conn-pill[data-tone='bad'] {
    --tone: var(--danger);
  }

  .conn-pill:hover {
    background: var(--glass-card-hover);
    color: var(--text-strong);
    border-color: var(--border-medium);
  }

  .conn-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tone);
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--tone) 22%, transparent);
  }

  .conn-dot.pulse {
    animation: dot-pulse 1.2s ease-in-out infinite;
  }

  .tool-btn {
    height: 28px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--glass-card-bg);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .tool-btn.icon-only {
    width: 28px;
    padding: 0;
    justify-content: center;
  }

  .tool-btn.subtle {
    border-color: transparent;
    background: transparent;
    color: var(--text-muted);
  }

  .tool-btn:hover:not(:disabled) {
    background: var(--glass-card-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .tool-btn.warn {
    color: var(--warning);
    border-color: var(--warning-border);
    background: var(--warning-soft);
  }

  .tool-btn.warn:hover:not(:disabled) {
    color: var(--warning);
    border-color: var(--warning);
    background: var(--warning-soft);
  }

  .tool-btn:disabled {
    cursor: default;
  }

  .run-btn {
    border-color: var(--accent-border);
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .run-btn:hover:not(:disabled) {
    background: var(--accent-soft);
    color: var(--text-strong);
    border-color: var(--accent-color);
  }

  .run-btn:disabled {
    opacity: 0.85;
  }

  .spinner {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid currentColor;
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }

  :global(.team-panel .spin) {
    animation: spin 0.8s linear infinite;
  }

  .banner-btn {
    height: 24px;
    padding: 0 8px;
    border-radius: 6px;
    border: 1px solid rgba(229, 72, 77, 0.35);
    background: transparent;
    color: var(--danger);
    font-size: 11px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
    flex-shrink: 0;
  }

  .banner-btn:hover:not(:disabled) {
    background: rgba(229, 72, 77, 0.15);
  }

  .conn-pill:focus-visible,
  .tool-btn:focus-visible,
  .banner-btn:focus-visible,
  .card-btn:focus-visible,
  .undo-btn:focus-visible,
  .send-btn:focus-visible,
  .path-chip:focus-visible,
  .scope-configure:focus-visible,
  .sec-link:focus-visible,
  .author-link:focus-visible,
  .card-prompt summary:focus-visible,
  .runs-toggle:focus-visible,
  .jump-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .feed-empty {
    margin: auto 0;
    padding: 24px 8px;
    text-align: center;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .empty-title {
    margin: 0;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .empty-hint {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .skeleton-row {
    display: flex;
    gap: 9px;
    align-items: flex-start;
  }

  .sk-avatar,
  .sk-lines {
    background: var(--bg-surface-hover);
    border-radius: 7px;
    animation: shimmer 1.4s ease-in-out infinite;
  }

  .sk-avatar {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
  }

  .sk-lines {
    flex: 1;
    height: 42px;
  }

  .feed-row {
    display: flex;
    gap: 9px;
    align-items: flex-start;
  }

  .user-row {
    justify-content: flex-end;
  }

  .user-bubble {
    max-width: 88%;
    padding: 8px 11px;
    border-radius: 10px;
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
  }

  .user-meta {
    justify-content: flex-end;
  }

  .avatar-wrap {
    position: relative;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .avatar,
  .activity-avatar {
    border-radius: 7px;
    color: #ffffff;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .avatar {
    width: 30px;
    height: 30px;
    font-size: 11.5px;
  }

  .msg-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .msg-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    line-height: 1.2;
  }

  .msg-author {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .role-badge {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--bg-selected);
    color: var(--text-secondary);
  }

  .msg-time {
    font-size: 10.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .msg-text {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .msg-text.md-content {
    white-space: normal;
  }

  .action-card {
    margin-top: 2px;
    padding: 11px 13px 12px;
    border-radius: 11px;
    border: 1px solid var(--border-subtle);
    background: var(--glass-card-bg);
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: border-color 120ms ease, box-shadow 120ms ease;
  }

  .action-card.pending {
    border-color: var(--border-medium);
  }

  .action-card.pending:hover {
    border-color: var(--accent-border);
  }

  .action-card:focus {
    outline: none;
    border-color: var(--accent-border);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent-color) 18%, transparent);
  }

  .action-card.started {
    border-color: var(--success-border);
  }

  .action-card.dismissed {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    padding: 7px 10px;
    border-style: dashed;
    border-color: var(--border-subtle);
    background: transparent;
  }

  .dismissed-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .undo-btn {
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: 5px;
  }

  .undo-btn:hover {
    background: var(--accent-soft);
  }

  .card-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .kind-badge {
    --kind: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px 1px 5px;
    border-radius: 4px;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--kind);
    background: color-mix(in srgb, var(--kind) 14%, transparent);
  }

  /* Kind is a category, not a status, so it stays neutral; colour only marks a finished card. */
  .kind-badge.status-done {
    --kind: var(--success);
  }

  .provider-chip {
    margin-left: auto;
    max-width: 50%;
  }

  .card-ref {
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .card-ref.muted {
    color: var(--text-muted);
  }

  .card-title {
    font-size: 13px;
    font-weight: 600;
    line-height: 1.35;
    color: var(--text-strong);
  }

  .card-summary {
    margin: 0;
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .card-tags {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    flex-wrap: wrap;
  }

  .card-tag {
    font-size: 10.5px;
    color: var(--text-muted);
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
  }

  .card-secondary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    opacity: 0;
    transition: opacity 140ms ease;
  }

  /* Secondary actions stay in tab order; focus-within reveals them for keyboard users. */
  .action-card:hover .card-secondary,
  .action-card:focus-within .card-secondary {
    opacity: 1;
  }

  @media (hover: none) {
    .card-secondary {
      opacity: 1;
    }
  }

  .card-btn {
    height: 27px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: 11.5px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .card-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .card-btn.primary {
    border: 1px solid var(--accent-border);
    background: var(--accent-color);
    color: #ffffff;
  }

  .card-btn.primary:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .card-btn.secondary {
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-strong);
  }

  .card-btn.secondary:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .card-btn.danger {
    border: 1px solid var(--danger-border);
    background: var(--danger);
    color: #ffffff;
  }

  .card-btn.danger:hover:not(:disabled) {
    filter: brightness(1.08);
  }

  .card-btn.ghost {
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
  }

  .card-btn.ghost:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }


  .activity-avatar {
    width: 18px;
    height: 18px;
    font-size: 8.5px;
    border-radius: 5px;
  }

  .typing-dots {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }

  .typing-dots span {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--text-secondary);
    animation: typing 1.2s ease-in-out infinite;
  }

  .typing-dots span:nth-child(2) {
    animation-delay: 0.15s;
  }

  .typing-dots span:nth-child(3) {
    animation-delay: 0.3s;
  }

  .activity-text {
    font-style: italic;
  }

  .team-composer textarea {
    flex: 1;
    min-width: 0;
    resize: none;
    min-height: 32px;
    max-height: 96px;
    field-sizing: content;
    padding: 6px 9px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: var(--font-sans);
    font-size: 12.5px;
    line-height: 1.4;
  }

  .team-composer textarea::placeholder {
    color: var(--text-muted);
  }

  .team-composer textarea:focus {
    outline: none;
    border-color: var(--accent-border);
  }

  .team-composer textarea:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .send-btn {
    width: 32px;
    height: 32px;
    flex-shrink: 0;
    border-radius: 8px;
    border: none;
    background: var(--accent-color);
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background-color 120ms ease, opacity 120ms ease;
  }

  .send-btn:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .send-btn:disabled {
    opacity: 0.4;
    cursor: default;
  }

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

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  @keyframes dot-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }

  @keyframes ring-pulse {
    0% {
      transform: scale(0.6);
      opacity: 0.9;
    }
    100% {
      transform: scale(1.7);
      opacity: 0;
    }
  }

  @keyframes typing {
    0%,
    60%,
    100% {
      transform: translateY(0);
      opacity: 0.4;
    }
    30% {
      transform: translateY(-2px);
      opacity: 1;
    }
  }

  @keyframes shimmer {
    0%,
    100% {
      opacity: 0.55;
    }
    50% {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .spinner,
    .conn-dot.pulse,
    .status-dot[data-health='running'],
    .ph-status[data-health='running'],
    .typing-dots span,
    .sk-avatar,
    .sk-lines,
    :global(.team-panel .spin) {
      animation: none;
    }

    .runs-toggle :global(.runs-chevron),
    .card-secondary {
      transition: none;
    }
  }
</style>
