<script lang="ts">
  import { ShieldCheck } from 'lucide-svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { createStickToBottomController, type StickToBottomController } from '../stickToBottom';
  import { store } from '../stores/app.svelte';
  import { grokBotStore } from '../stores/grokBot.svelte';
  import { teamStore } from '../stores/team.svelte';
  import { formatDayLabel, messageDayKey } from '../teamDisplay';
  import type { PersonaBuilderDraft, TeamLiveStream, TeamMessage } from '../teamTypes';
  import PermissionCard from './PermissionCard.svelte';
  import ScrollToBottomPill from './ScrollToBottomPill.svelte';
  import StreamingStatusRow from './StreamingStatusRow.svelte';
  import TeamPersonaBuilder from './TeamPersonaBuilder.svelte';
  import TeamPersonaModal from './TeamPersonaModal.svelte';
  import TeamAllHeader from './team/TeamAllHeader.svelte';
  import TeamFeedComposer from './team/TeamFeedComposer.svelte';
  import TeamFeedMessage from './team/TeamFeedMessage.svelte';
  import TeamPersonaHeader from './team/TeamPersonaHeader.svelte';
  import TeamRecentRuns from './team/TeamRecentRuns.svelte';
  import TeamTriggerForm from './team/TeamTriggerForm.svelte';
  import { Banner, Button, EmptyState } from './ui';

  interface Props {
    /** Only the centered main-workspace layout exists; kept so existing call sites type-check. */
    variant?: 'full';
  }

  const _props: Props = $props();

  const CLOCK_TICK_MS = 30_000;
  const RECENT_RUNS_LIMIT = 10;

  let personaModal = $state<{
    personaId: string | null;
    startNew: boolean;
    draft?: PersonaBuilderDraft | null;
    draftId?: string | null;
  } | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);

  let triggerOpen = $state(false);
  let triggerEvent = $state('');
  let triggerSource = $state('manual');
  let triggerPayload = $state('');

  let columnEl = $state<HTMLDivElement | null>(null);
  let dockEl = $state<HTMLDivElement | null>(null);
  let scroller: StickToBottomController | null = null;
  let pinned = $state(true);
  let showJumpPill = $state(false);
  let newCount = $state(0);
  // Non-reactive: feed size last seen, so only arrivals while scrolled up count as "new".
  let lastFeedSize = 0;

  let nowMs = $state(Date.now());

  const selectedPersona = $derived(
    teamStore.selectedPersona === 'all' ? undefined : teamStore.getPersona(teamStore.selectedPersona)
  );
  const showBuilder = $derived(teamStore.builderVisible);
  const isRemote = $derived(teamStore.brainConfig.mode === 'remote');

  const teamPermissions = $derived(
    store.pendingPermissions.filter((p) =>
      selectedPersona
        ? p.chat_id === `team:${selectedPersona.id}`
        : p.chat_id.startsWith('team:')
    )
  );

  // Keyed on the id: the persona object is rebuilt whenever its running state changes.
  const selectedPersonaId = $derived(selectedPersona?.id ?? null);

  const recentRuns = $derived(
    selectedPersonaId ? teamStore.triggersForPersona(selectedPersonaId).slice(0, RECENT_RUNS_LIMIT) : []
  );
  const activeRun = $derived(selectedPersonaId ? teamStore.activeTriggerFor(selectedPersonaId) : undefined);

  const feedSize = $derived(teamStore.filteredMessages.length + teamPermissions.length);

  const liveStreams = $derived(teamStore.visibleLiveStreams);
  // The status row can only expand one bot's trace; with several bots streaming it stays a summary.
  const statusStream = $derived(liveStreams.length === 1 ? liveStreams[0] : undefined);

  function liveMessage(stream: TeamLiveStream): TeamMessage {
    return {
      id: `live:${stream.personaId}:${stream.triggerId}`,
      authorKind: 'persona',
      personaId: stream.personaId,
      text: stream.text,
      timestamp: '',
      createdAt: new Date(stream.startedAt).toISOString(),
      actionCard: null,
      toolCalls: [],
      thoughts: [],
      route: stream.route
    };
  }

  const runningPersonas = $derived(teamStore.personas.filter((p) => teamStore.isPersonaRunning(p.id)));
  const replyPersona = $derived(teamStore.getPersona(teamStore.replyPendingPersonaId));
  const activityText = $derived.by(() => {
    if (selectedPersona && teamStore.isPersonaRunning(selectedPersona.id)) {
      return teamStore.runningDetails[selectedPersona.id] || `${selectedPersona.name} is working`;
    }
    if (replyPersona && (!selectedPersona || replyPersona.id === selectedPersona.id)) {
      return teamStore.runningDetails[replyPersona.id] || `${replyPersona.name} is typing`;
    }
    // Stream events can land before the runner status that marks the bot as running.
    if (statusStream) {
      const p = teamStore.getPersona(statusStream.personaId);
      return (p && teamStore.runningDetails[p.id]) || `${p?.name ?? 'A bot'} is working`;
    }
    if (selectedPersona) return '';
    if (runningPersonas.length === 1) {
      const p = runningPersonas[0];
      return teamStore.runningDetails[p.id] || `${p.name} is working`;
    }
    if (runningPersonas.length > 1) return `${runningPersonas.length} teammates are working`;
    if (teamStore.replyPendingPersonaId) return 'A bot is typing';
    return '';
  });
  const activityActive = $derived(activityText.length > 0);
  // The store has no run start for chat replies or Run Check, so time from when activity first shows;
  // a single bot's trigger run carries its real start.
  let activitySince = $state(0);
  $effect(() => {
    if (activityActive) untrack(() => (activitySince ||= Date.now()));
    else activitySince = 0;
  });
  const activityStartedAt = $derived.by(() => {
    const triggerStart = activeRun?.startedAt ? Date.parse(activeRun.startedAt) : NaN;
    return Number.isFinite(triggerStart) ? triggerStart : activitySince || Date.now();
  });

  onMount(() => {
    // Optional integration: backends without Grok Bot (older builds, remote brains) 404 here.
    void grokBotStore.loadBots().catch(() => {});
    const timer = setInterval(() => (nowMs = Date.now()), CLOCK_TICK_MS);
    return () => clearInterval(timer);
  });

  $effect(() => {
    const node = scrollEl;
    const contentEl = columnEl;
    const dock = dockEl;
    if (!node) return;
    const controller = untrack(() =>
      createStickToBottomController(node, {
        contentEl,
        dockEl: dock,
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

  // The live row appearing or clearing changes the feed height; pinned readers should follow it.
  $effect(() => {
    void activityActive;
    untrack(() => void tick().then(() => scroller?.notifyContentChanged()));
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
    untrack(() => {
      newCount = 0;
      lastFeedSize = feedSize;
      void tick().then(() => scroller?.scrollToBottom({ smooth: false, forcePin: true }));
    });
    if (!id) return;
    void teamStore.loadTriggers(id, RECENT_RUNS_LIMIT).catch(() => {});
  });

  function jumpToLatest() {
    newCount = 0;
    scroller?.scrollToBottom({ smooth: true, forcePin: true });
  }

  function followSent() {
    newCount = 0;
    void tick().then(() => scroller?.scrollToBottom({ smooth: false, forcePin: true }));
  }

  function showDaySeparator(messages: TeamMessage[], index: number): boolean {
    const key = messageDayKey(messages[index].createdAt);
    if (!key) return false;
    return index === 0 || messageDayKey(messages[index - 1].createdAt) !== key;
  }

  function closeTrigger() {
    triggerOpen = false;
    requestAnimationFrame(() => document.getElementById('team-trigger-toggle')?.focus());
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
    onOpenManualForm={(draft, draftId) =>
      (personaModal = { personaId: null, startNew: true, draft, draftId })}
  />
{:else}
<div class="team-panel">
  <div class="team-scroll" bind:this={scrollEl}>
    <div class="team-head">
      {#if selectedPersona}
        {@const persona = selectedPersona}
        <TeamPersonaHeader
          {persona}
          {nowMs}
          {triggerOpen}
          onToggleTrigger={() => (triggerOpen = !triggerOpen)}
          onEdit={() => (personaModal = { personaId: persona.id, startNew: false })}
        />
      {:else}
        <TeamAllHeader onManagePersonas={() => (personaModal = { personaId: null, startNew: false })} />
      {/if}
    </div>

    <div class="team-body">
      <div class="team-column" bind:this={columnEl}>
        {#if selectedPersona}
          {@const persona = selectedPersona}
          {#if triggerOpen}
            <TeamTriggerForm
              {persona}
              bind:event={triggerEvent}
              bind:source={triggerSource}
              bind:payload={triggerPayload}
              onClose={closeTrigger}
            />
          {/if}

          {#if persona.lastError}
            <Banner tone="error" title="Last run failed">
              <span class="pre-wrap">{persona.lastError}</span>
            </Banner>
          {/if}

          {#if recentRuns.length > 0}
            <TeamRecentRuns runs={recentRuns} {activeRun} {nowMs} />
          {/if}
        {/if}

        {#if teamStore.connectionStatus === 'error'}
          <Banner tone="error" title={isRemote ? 'Cloud Brain unreachable' : 'Bot brain offline'}>
            <span class="pre-wrap">{teamStore.connectionError || 'The team backend did not respond.'}</span>
            {#snippet actions()}
              <Button size="xs" loading={teamStore.isLoading} onclick={() => void teamStore.refresh()}>
                {teamStore.isLoading ? 'Retrying…' : 'Retry'}
              </Button>
            {/snippet}
          </Banner>
        {/if}

        <div
          class="team-feed"
          role="log"
          aria-label={selectedPersona ? `Messages from ${selectedPersona.name}` : 'Bot messages'}
          aria-busy={teamStore.isLoading}
        >
          {#if teamStore.isLoading && teamStore.filteredMessages.length === 0}
            <div class="feed-skeleton" aria-hidden="true">
              <div class="skeleton-row"><span class="sk-avatar"></span><span class="sk-lines"></span></div>
              <div class="skeleton-row"><span class="sk-avatar"></span><span class="sk-lines"></span></div>
            </div>
          {:else if teamStore.filteredMessages.length === 0 && liveStreams.length === 0}
            <EmptyState
              compact
              title={selectedPersona ? `No messages from ${selectedPersona.name} yet` : 'Your team is quiet'}
              description={selectedPersona && selectedPersona.runtime !== 'llm'
                ? 'Fire a trigger or run a check to wake this bot up.'
                : 'Run a check to have your bots scan Linear and recent chats.'}
            />
          {/if}

          {#each teamStore.filteredMessages as msg, i (msg.id)}
            {#if showDaySeparator(teamStore.filteredMessages, i)}
              <div class="day-separator" role="separator" aria-label={formatDayLabel(msg.createdAt, nowMs)}>
                <span aria-hidden="true">{formatDayLabel(msg.createdAt, nowMs)}</span>
              </div>
            {/if}
            <div class="msg-slot">
              <TeamFeedMessage
                {msg}
                filtered={Boolean(selectedPersona)}
                isLast={i === teamStore.filteredMessages.length - 1 && !activityActive && liveStreams.length === 0}
              />
            </div>
          {/each}

          {#each liveStreams as stream (stream.personaId)}
            {#if stream.text}
              <div class="msg-slot">
                <TeamFeedMessage msg={liveMessage(stream)} filtered={Boolean(selectedPersona)} streaming />
              </div>
            {/if}
          {/each}

          {#if teamPermissions.length > 0}
            <section class="perm-section" aria-label="Bot approvals waiting for you">
              <h2 class="perm-heading">
                <ShieldCheck size={12} aria-hidden="true" />
                Waiting for your approval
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

          {#if activityActive}
            <div class="live-row">
              <StreamingStatusRow
                label={activityText}
                startedAt={statusStream?.startedAt ?? activityStartedAt}
                toolCalls={statusStream?.toolCalls ?? []}
                thoughts={statusStream?.thoughts ?? []}
                expandable={statusStream !== undefined}
              />
            </div>
          {/if}
        </div>
      </div>
    </div>

    <div class="composer-dock" bind:this={dockEl}>
      <span class="sr-only" aria-live="polite" aria-atomic="true">
        {newCount > 0 ? `${newCount} new ${newCount === 1 ? 'message' : 'messages'}` : ''}
      </span>
      <ScrollToBottomPill
        visible={showJumpPill || (!pinned && newCount > 0)}
        onclick={jumpToLatest}
        label={newCount > 0 ? `${newCount} new` : 'Latest'}
        ariaLabel={newCount > 0
          ? `${newCount} new ${newCount === 1 ? 'message' : 'messages'}. Scroll to latest`
          : 'Scroll to latest messages'}
      />
      <div class="composer-dock-inner">
        <TeamFeedComposer {selectedPersona} onSent={followSent} />
      </div>
    </div>
  </div>
</div>
{/if}

{#if personaModal}
  <TeamPersonaModal
    initialPersonaId={personaModal.personaId ?? selectedPersona?.id ?? null}
    startNew={personaModal.startNew}
    initialDraft={personaModal.draft ?? null}
    onCreated={(created) => {
      const sourceDraftId = personaModal?.draftId ?? null;
      personaModal = null;
      if (sourceDraftId) teamStore.discardDraft(sourceDraftId);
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

  /* Same shell as ChatView: one scroller with a sticky header and a sticky composer dock. */
  .team-scroll {
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow-y: auto;
    overflow-x: hidden;
    overscroll-behavior-x: none;
    display: flex;
    flex-direction: column;
  }

  .team-head {
    position: sticky;
    top: 0;
    z-index: 15;
    flex: none;
    min-width: 0;
    background: var(--bg-chat);
  }

  .team-body {
    flex: 1 0 auto;
    min-width: 0;
    padding: 10px 20px 14px;
  }

  .team-column {
    width: 100%;
    max-width: 760px;
    min-width: 0;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .pre-wrap {
    white-space: pre-wrap;
    word-break: break-word;
  }

  /* --- Feed ---------------------------------------------------------------- */

  .team-feed {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .msg-slot {
    min-width: 0;
    max-width: 100%;
  }

  /* 20px between turns, matching ChatView's .msg-slot rhythm. */
  .msg-slot:not(:first-child) :global(.msg-row.user) {
    padding-top: 20px;
  }

  .live-row {
    padding: 4px 0;
  }

  .feed-skeleton {
    padding: 24px 8px;
    display: flex;
    flex-direction: column;
    gap: 10px;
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

  .day-separator {
    display: flex;
    margin: 14px 0 6px;
    align-items: center;
    gap: 10px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.03em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .day-separator:first-child {
    margin-top: 4px;
  }

  .day-separator::before,
  .day-separator::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--border-subtle);
  }

  .perm-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 16px;
  }

  .perm-heading {
    margin: 0;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--warning);
  }

  .perm-owner {
    margin: 0 0 -4px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  /* --- Composer dock (mirrors ChatView's .composer-dock) ------------------- */

  .composer-dock {
    position: sticky;
    bottom: 0;
    z-index: 25;
    flex-shrink: 0;
    min-width: 0;
    padding: 6px 20px 12px;
    background: linear-gradient(
      to bottom,
      color-mix(in srgb, var(--bg-chat) 0%, transparent) 0%,
      var(--bg-chat) 14px
    );
  }

  .composer-dock-inner {
    width: 100%;
    max-width: 760px;
    min-width: 0;
    margin: 0 auto;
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
    .sk-avatar,
    .sk-lines {
      animation: none;
    }
  }
</style>
