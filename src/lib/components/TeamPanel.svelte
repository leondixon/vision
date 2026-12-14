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
    Laptop
  } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import type { TeamActionCard, TeamPersona } from '../teamTypes';
  import TeamPersonaModal from './TeamPersonaModal.svelte';

  interface Props {
    onOpenBrainSettings: () => void;
    onStartChat: (card: TeamActionCard) => Promise<void>;
  }

  let { onOpenBrainSettings, onStartChat }: Props = $props();

  const KIND_LABELS: Record<TeamActionCard['kind'], string> = {
    linear: 'Linear',
    pr: 'PR',
    qa: 'QA',
    chat: 'Chat'
  };

  let draft = $state('');
  let sending = $state(false);
  let startingCardId = $state<string | null>(null);
  let personaModalOpen = $state(false);
  let feedEl = $state<HTMLDivElement | null>(null);
  let filterListEl = $state<HTMLDivElement | null>(null);

  const filterOptions = $derived<{ id: string; label: string; persona: TeamPersona | null }[]>([
    { id: 'all', label: 'All', persona: null },
    ...teamStore.personas.map((p) => ({ id: p.id, label: p.name, persona: p }))
  ]);

  const selectedPersona = $derived(
    teamStore.selectedPersona === 'all' ? undefined : teamStore.getPersona(teamStore.selectedPersona)
  );

  const isRemote = $derived(teamStore.brainConfig.mode === 'remote');
  const connectionTone = $derived.by((): 'ok' | 'warn' | 'bad' => {
    const status = teamStore.connectionStatus;
    if (status === 'connected') return 'ok';
    if (status === 'connecting') return 'warn';
    if (status === 'error') return 'bad';
    return isRemote ? 'bad' : 'ok';
  });
  const connectionLabel = $derived(isRemote ? 'Cloud VM' : 'Local');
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
    if (runningPersonas.length === 1) return `${runningPersonas[0].name} is running a check…`;
    if (runningPersonas.length > 1) return `${runningPersonas.length} teammates are running checks…`;
    if (teamStore.isAnyRunning) return 'Team is running checks…';
    if (teamStore.replyPendingPersonaId) return 'Team is typing…';
    return '';
  });
  const activityPersona = $derived(replyPersona ?? runningPersonas[0]);

  const runCheckLabel = $derived(
    selectedPersona ? `Run check for ${selectedPersona.name}` : 'Run check for all enabled personas'
  );

  const composerPlaceholder = $derived(
    selectedPersona ? `Message ${selectedPersona.name} (${selectedPersona.role})…` : 'Message your team…'
  );

  $effect(() => {
    void teamStore.filteredMessages.length;
    void activityText;
    void scrollToBottom();
  });

  async function scrollToBottom() {
    await tick();
    if (feedEl) feedEl.scrollTop = feedEl.scrollHeight;
  }

  function selectFilter(id: string) {
    teamStore.setFilter(id);
  }

  function handleFilterKeydown(e: KeyboardEvent, idx: number) {
    const count = filterOptions.length;
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % count;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + count) % count;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = count - 1;
    else return;

    e.preventDefault();
    selectFilter(filterOptions[nextIdx].id);
    const tabs = filterListEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[nextIdx]?.focus();
  }

  function reportError(err: unknown, fallback: string) {
    store.showToast(err instanceof Error && err.message ? err.message : fallback, 4000);
  }

  async function handleRunCheck() {
    if (teamStore.isAnyRunning) return;
    try {
      if (selectedPersona) await teamStore.runPersona(selectedPersona.id);
      else await teamStore.runAllPersonas();
    } catch (err) {
      reportError(err, 'Team check failed');
    }
  }

  async function handleRetry() {
    try {
      await teamStore.refresh();
    } catch (err) {
      reportError(err, 'Still unable to reach the team brain');
    }
  }

  async function handleStartChat(card: TeamActionCard) {
    if (startingCardId) return;
    startingCardId = card.id;
    try {
      await onStartChat(card);
    } catch (err) {
      reportError(err, `Failed to start chat for ${card.refCode}`);
    } finally {
      startingCardId = null;
    }
  }

  function handleOpenStartedChat(card: TeamActionCard) {
    if (!card.startedChatId) return;
    void store.selectChat(card.startedChatId);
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

  async function handleResetDemo() {
    try {
      await teamStore.resetDemo();
    } catch (err) {
      reportError(err, 'Failed to reset team feed');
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
</script>

<div class="team-panel">
  <div class="team-toolbar">
    <button
      type="button"
      class="conn-pill"
      data-tone={connectionTone}
      onclick={onOpenBrainSettings}
      aria-label={`Team brain: ${connectionLabel}, ${connectionStatusText}. Open Cloud Brain settings`}
      title={isRemote && teamStore.brainConfig.remoteUrl
        ? `${teamStore.brainConfig.remoteUrl} · ${connectionStatusText}`
        : `Personas run on this Mac · ${connectionStatusText}`}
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

    <div class="toolbar-actions">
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
        onclick={() => (personaModalOpen = true)}
        aria-haspopup="dialog"
        aria-label="Manage team personas"
        title="Manage personas"
      >
        <SlidersHorizontal size={13} aria-hidden="true" />
      </button>

      <button
        type="button"
        class="tool-btn icon-only"
        onclick={() => void handleResetDemo()}
        aria-label="Reset team feed"
        title="Reset team feed"
      >
        <RotateCcw size={12} aria-hidden="true" />
      </button>
    </div>
  </div>

  {#if teamStore.connectionStatus === 'error'}
    <div class="conn-banner" role="alert">
      <AlertTriangle size={14} aria-hidden="true" />
      <div class="conn-banner-text">
        <strong>{isRemote ? 'Cloud VM unreachable' : 'Team brain offline'}</strong>
        <span>{teamStore.connectionError || 'The team backend did not respond.'}</span>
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

  <div
    bind:this={filterListEl}
    class="persona-filters"
    role="tablist"
    aria-label="Filter team feed by persona"
  >
    {#each filterOptions as opt, idx (opt.id)}
      {@const selected = teamStore.selectedPersona === opt.id}
      {@const pending = opt.persona ? teamStore.pendingCountByPersona(opt.persona.id) : teamStore.pendingCount}
      {@const running = opt.persona ? teamStore.isPersonaRunning(opt.persona.id) : false}
      <button
        type="button"
        role="tab"
        aria-selected={selected}
        aria-label={`${opt.label}${opt.persona ? `, ${opt.persona.role}` : ''}${running ? ', running a check' : ''}${pending > 0 ? `, ${pending} pending` : ''}`}
        tabindex={selected ? 0 : -1}
        class="persona-pill"
        class:active={selected}
        class:disabled-persona={opt.persona && !opt.persona.enabled}
        onclick={() => selectFilter(opt.id)}
        onkeydown={(e) => handleFilterKeydown(e, idx)}
      >
        {#if opt.persona}
          <span
            class="pill-dot"
            class:idle={opt.persona.status === 'idle' || !opt.persona.enabled}
            class:running
            style:--dot-color={opt.persona.accent}
            aria-hidden="true"
          ></span>
        {/if}
        <span>{opt.label}</span>
        {#if pending > 0}
          <span class="pill-count" aria-hidden="true">{pending}</span>
        {/if}
      </button>
    {/each}
  </div>

  <div
    bind:this={feedEl}
    class="team-feed"
    role="log"
    aria-label="Team chat messages"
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
          {selectedPersona ? `No messages from ${selectedPersona.name} yet` : 'Your team is quiet'}
        </p>
        <p class="empty-hint">Run a check to have your personas scan Linear and recent chats.</p>
      </div>
    {/if}

    {#each teamStore.filteredMessages as msg (msg.id)}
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
        {@const authorName = persona?.name ?? 'Team'}
        <article
          class="feed-row persona-row"
          aria-label={`Message from ${authorName}${persona ? `, ${persona.role}` : ''}`}
        >
          <div class="avatar-wrap" aria-hidden="true">
            <span class="avatar" style:background={persona?.accent ?? 'var(--bg-surface-active)'}>
              {persona?.initials ?? '··'}
            </span>
            {#if persona}
              <span
                class="status-dot"
                class:idle={persona.status === 'idle'}
                class:running={teamStore.isPersonaRunning(persona.id)}
              ></span>
            {/if}
          </div>

          <div class="msg-body">
            <div class="msg-meta">
              <span class="msg-author">{authorName}</span>
              {#if persona}
                <span class="role-badge">{persona.role}</span>
              {/if}
              <span class="msg-time">{msg.timestamp}</span>
            </div>

            <p class="msg-text">{msg.text}</p>

            {#if msg.actionCard}
              {@const card = msg.actionCard}
              {#if card.status === 'dismissed'}
                <div class="action-card dismissed" role="group" aria-label={`Dismissed suggestion ${card.refCode}`}>
                  <span class="dismissed-label">
                    <span class="card-ref muted">{card.refCode}</span>
                    <span>Dismissed</span>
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
                  class="action-card"
                  class:started={card.status === 'started'}
                  role="group"
                  aria-label={`${KIND_LABELS[card.kind]} suggestion ${card.refCode}: ${card.title}`}
                >
                  <div class="card-top">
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
                    <span class="card-ref">{card.refCode}</span>
                  </div>

                  <div class="card-title">{card.title}</div>
                  {#if card.summary}
                    <p class="card-summary">{card.summary}</p>
                  {/if}

                  {#if card.tags.length > 0}
                    <ul class="card-tags" aria-label="Tags">
                      {#each card.tags as tag, i (`${tag}-${i}`)}
                        <li class="card-tag">{tag}</li>
                      {/each}
                    </ul>
                  {/if}

                  <div class="card-actions">
                    {#if card.status === 'started'}
                      <span class="started-pill">
                        <CheckCircle2 size={12} aria-hidden="true" />
                        <span>Chat started</span>
                      </span>
                      {#if card.startedChatId}
                        <button
                          type="button"
                          class="card-btn secondary"
                          onclick={() => handleOpenStartedChat(card)}
                          aria-label={`Open chat for ${card.refCode}`}
                        >
                          <span>Open Chat</span>
                          <ArrowUpRight size={12} aria-hidden="true" />
                        </button>
                      {/if}
                    {:else}
                      <button
                        type="button"
                        class="card-btn primary"
                        disabled={startingCardId !== null}
                        aria-busy={startingCardId === card.id}
                        onclick={() => void handleStartChat(card)}
                        aria-label={`Start chat for ${card.refCode}: ${card.title}`}
                      >
                        <Play size={11} aria-hidden="true" />
                        <span>{startingCardId === card.id ? 'Starting…' : 'Start Chat'}</span>
                      </button>

                      <button
                        type="button"
                        class="card-btn ghost"
                        disabled={startingCardId === card.id}
                        onclick={() => void handleDismiss(card)}
                        aria-label={`Dismiss ${card.refCode}`}
                      >
                        <X size={12} aria-hidden="true" />
                        <span>Dismiss</span>
                      </button>
                    {/if}
                  </div>
                </div>
              {/if}
            {/if}
          </div>
        </article>
      {/if}
    {/each}
  </div>

  <div class="activity-row" class:active={Boolean(activityText)} aria-live="polite" role="status">
    {#if activityText}
      <span class="activity-avatar" style:background={activityPersona?.accent ?? 'var(--accent-color)'} aria-hidden="true">
        {activityPersona?.initials ?? '··'}
      </span>
      <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
      <span class="activity-text">{activityText}</span>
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
      {selectedPersona ? `Message ${selectedPersona.name}` : 'Message your AI team'}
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
      aria-label={selectedPersona ? `Send message to ${selectedPersona.name}` : 'Send message to team'}
      title="Send (Enter)"
    >
      <Send size={13} aria-hidden="true" />
    </button>
  </form>
</div>

{#if personaModalOpen}
  <TeamPersonaModal
    initialPersonaId={selectedPersona?.id ?? null}
    onClose={() => (personaModalOpen = false)}
  />
{/if}

<style>
  .team-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }

  .team-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px 6px;
    flex-shrink: 0;
  }

  .conn-pill {
    --tone: #3fb950;
    height: 24px;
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
    --tone: #f59e0b;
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

  .toolbar-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .tool-btn {
    height: 24px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .tool-btn.icon-only {
    width: 24px;
    padding: 0;
    justify-content: center;
  }

  .tool-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .tool-btn:disabled {
    cursor: default;
  }

  .run-btn {
    border-color: var(--accent-border);
    color: var(--accent-color);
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

  .conn-banner {
    margin: 0 10px 6px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid rgba(229, 72, 77, 0.3);
    background: rgba(229, 72, 77, 0.1);
    color: var(--danger);
    display: flex;
    align-items: flex-start;
    gap: 8px;
    flex-shrink: 0;
  }

  .conn-banner-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: 11.5px;
    line-height: 1.35;
  }

  .conn-banner-text strong {
    font-weight: 600;
  }

  .conn-banner-text span {
    color: var(--text-secondary);
    word-break: break-word;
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

  .persona-filters {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 10px 8px;
    border-bottom: 1px solid var(--border-subtle);
    overflow-x: auto;
    scrollbar-width: none;
    flex-shrink: 0;
  }

  .persona-filters::-webkit-scrollbar {
    display: none;
  }

  .persona-pill {
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .persona-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .persona-pill.active {
    background: var(--bg-selected);
    border-color: var(--border-subtle);
    color: var(--text-strong);
  }

  .persona-pill.disabled-persona:not(.active) {
    color: var(--text-muted);
  }

  .conn-pill:focus-visible,
  .tool-btn:focus-visible,
  .banner-btn:focus-visible,
  .persona-pill:focus-visible,
  .card-btn:focus-visible,
  .undo-btn:focus-visible,
  .send-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .pill-dot {
    position: relative;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--dot-color);
  }

  .pill-dot.idle {
    opacity: 0.5;
  }

  .pill-dot.running::after {
    content: '';
    position: absolute;
    inset: -3px;
    border-radius: 50%;
    border: 1.5px solid var(--dot-color);
    animation: ring-pulse 1.4s ease-out infinite;
  }

  .pill-count {
    font-size: 10.5px;
    font-weight: 600;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    line-height: 15px;
  }

  .team-feed {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 12px 8px;
    display: flex;
    flex-direction: column;
    gap: 14px;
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
    width: 26px;
    height: 26px;
    font-size: 10.5px;
  }

  .status-dot {
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #3fb950;
    border: 2px solid var(--bg-surface);
  }

  .status-dot.idle {
    background: #f59e0b;
  }

  .status-dot.running {
    background: var(--accent-color);
    animation: dot-pulse 1.2s ease-in-out infinite;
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
    font-size: 12.5px;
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
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .action-card {
    margin-top: 2px;
    padding: 10px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .action-card.started {
    border-color: rgba(63, 185, 80, 0.3);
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
    color: var(--accent-color);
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
    --kind: var(--accent-color);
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

  .kind-badge[data-kind='pr'] {
    --kind: #3fb950;
  }

  .kind-badge[data-kind='qa'] {
    --kind: #f59e0b;
  }

  .kind-badge[data-kind='chat'] {
    --kind: var(--skill-blue);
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
    font-size: 12.5px;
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
    font-size: 10px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 3px;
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

  .card-btn.ghost {
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
  }

  .card-btn.ghost:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .started-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: #3fb950;
  }

  .activity-row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 12px;
    min-height: 0;
    flex-shrink: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .activity-row.active {
    padding: 4px 12px 8px;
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

  .team-composer {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding: 9px 10px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    flex-shrink: 0;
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
    .pill-dot.running::after,
    .status-dot.running,
    .typing-dots span,
    .sk-avatar,
    .sk-lines,
    :global(.team-panel .spin) {
      animation: none;
    }
  }
</style>
