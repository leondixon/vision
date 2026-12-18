<script lang="ts">
  import {
    ArrowLeft,
    ArrowUpRight,
    Bot,
    Check,
    CheckCircle2,
    Clock,
    Cloud,
    Copy,
    Cpu,
    Pencil,
    Plus,
    RotateCcw,
    SlidersHorizontal,
    Sparkles,
    Trash2,
    UserPlus
  } from 'lucide-svelte';
  import { onDestroy, tick, untrack } from 'svelte';
  import { draftDisplayName, type BotDraftEntry } from '../botDrafts';
  import { createStickToBottomController, type StickToBottomController } from '../stickToBottom';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import { formatScheduleInterval, personaRuntimeLabel } from '../teamDisplay';
  import type { PersonaBuilderDraft, PersonaRuntime, TeamPersona } from '../teamTypes';
  import type { BadgeTone } from './ui/types';
  import ChatComposer from './ChatComposer.svelte';
  import RobotAvatar from './RobotAvatar.svelte';
  import ScrollToBottomPill from './ScrollToBottomPill.svelte';
  import StreamingStatusRow from './StreamingStatusRow.svelte';
  import MessageMarkdown from './message/MessageMarkdown.svelte';
  import UserMessageBubble from './message/UserMessageBubble.svelte';
  import { writeClipboard } from './message/clipboard';
  import Badge from './ui/Badge.svelte';
  import Button from './ui/Button.svelte';
  import IconButton from './ui/IconButton.svelte';

  interface Props {
    /** Allow leaving the builder back to the All Bots feed (true when personas exist). */
    canGoBack?: boolean;
    onBack?: () => void;
    /** Open the manual persona form, optionally prefilled with the current chat draft. */
    onOpenManualForm?: (draft?: PersonaBuilderDraft | null, draftId?: string | null) => void;
  }

  let { canGoBack = false, onBack, onOpenManualForm }: Props = $props();

  const STARTER_PROMPTS = [
    'Build a PR & code reviewer who catches bugs and reliability risks',
    'Build a PM who triages my Linear backlog and flags quick wins',
    'Build a QA bot that checks accessibility and test coverage',
    'Build a Release Ops watcher for CI failures and deploys'
  ];

  const WELCOME_MESSAGE =
    "Tell me about the bot you'd like to add — what should they watch, review, or help you with? " +
    "We'll shape their role, instructions, runtime, and schedule together, and create them as soon as they feel right.";

  const COPY_FEEDBACK_MS = 1500;

  let copiedId = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  let composerRef = $state<ReturnType<typeof ChatComposer> | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let transcriptEl = $state<HTMLDivElement | null>(null);
  let dockEl = $state<HTMLDivElement | null>(null);
  let scroller: StickToBottomController | null = null;
  let showJumpPill = $state(false);

  const activeDraft = $derived(teamStore.activeDraft);
  const activeDraftId = $derived(activeDraft?.id ?? null);
  const entries = $derived(activeDraft?.entries ?? []);
  const currentDraft = $derived(activeDraft?.currentDraft ?? null);
  const createdPersona = $derived(activeDraft?.createdPersona ?? null);
  const thinking = $derived(activeDraft?.thinking ?? false);
  const creating = $derived(activeDraft?.creating ?? false);
  const errorText = $derived(activeDraft?.errorText ?? null);

  // Each draft keeps its own composer text so switching drafts in the sidebar never leaks input.
  const composerDraftKey = $derived(
    activeDraftId ? `team:builder:${activeDraftId}` : 'team:builder:new'
  );

  const lastEntry = $derived(entries.length > 0 ? entries[entries.length - 1] : null);
  const canRetry = $derived(
    Boolean(activeDraft && !thinking && !creating && !createdPersona && lastEntry?.role === 'user')
  );
  const activeSuggestions = $derived.by(() => {
    if (thinking || creating || createdPersona) return [];
    if (entries.length === 0) return STARTER_PROMPTS;
    if (lastEntry?.role === 'assistant' && lastEntry.suggestions?.length) {
      return lastEntry.suggestions;
    }
    return [];
  });
  const headerSubtitle = $derived(
    thinking
      ? 'Shaping your bot — safe to switch back to a chat while it works.'
      : currentDraft && !createdPersona
        ? currentDraft.role
        : ''
  );
  const composerPlaceholder = $derived(
    createdPersona
      ? 'Describe another bot to create…'
      : currentDraft
        ? `Refine ${currentDraft.name} (rename, change cadence, add rules, or say "create it")…`
        : 'Describe the bot you want to create…'
  );

  // Shaping runs in the store and survives switching drafts, so its start time comes from the
  // session (stamped when the request starts). Creating has no stored start, so track it locally.
  let creatingStartedAt = $state(Date.now());
  let wasCreating = false;
  $effect(() => {
    const busy = creating;
    if (busy && !wasCreating) creatingStartedAt = Date.now();
    wasCreating = busy;
  });
  const statusStartedAt = $derived(
    creating
      ? creatingStartedAt
      : activeDraft
        ? Date.parse(activeDraft.updatedAt) || Date.now()
        : Date.now()
  );

  $effect(() => {
    const node = scrollEl;
    const contentEl = transcriptEl;
    const dock = dockEl;
    if (!node) return;
    const controller = untrack(() =>
      createStickToBottomController(node, {
        contentEl,
        dockEl: dock,
        onStateChange: (state) => {
          showJumpPill = state.showJumpPill;
        }
      })
    );
    scroller = controller;
    return () => {
      controller.destroy();
      if (scroller === controller) scroller = null;
    };
  });

  // Opening another draft lands on its latest turn.
  $effect(() => {
    void activeDraftId;
    void tick().then(() => scroller?.scrollToBottom({ smooth: false, forcePin: true }));
  });

  // A turn the user just sent always scrolls into view; replies only follow a pinned reader.
  $effect(() => {
    void entries.length;
    void thinking;
    void creating;
    void errorText;
    const userJustSent = untrack(() => lastEntry?.role === 'user' && thinking);
    void tick().then(() => {
      if (userJustSent) scroller?.scrollToBottom({ forcePin: true });
      else scroller?.notifyContentChanged();
    });
  });

  onDestroy(() => {
    if (copiedTimer) clearTimeout(copiedTimer);
  });

  function jumpToLatest() {
    scroller?.scrollToBottom({ forcePin: true });
  }

  async function copyEntry(entry: BotDraftEntry) {
    if (!(await writeClipboard(entry.content))) return;
    copiedId = entry.id;
    if (copiedTimer) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => (copiedId = null), COPY_FEEDBACK_MS);
  }

  function focusComposer() {
    requestAnimationFrame(() => composerRef?.focus());
  }

  // clearDraft() targets the composer's current key: clear the outgoing draft's text, then the
  // fresh 'new' slot once the key has switched, so neither leaks into the next draft.
  async function discardCurrentDraft() {
    composerRef?.clearDraft();
    if (activeDraft) {
      teamStore.discardDraft(activeDraft.id);
    }
    await tick();
    composerRef?.clearDraft();
    focusComposer();
  }

  async function startNewDraft() {
    composerRef?.clearDraft();
    teamStore.openPersonaBuilder();
    await tick();
    composerRef?.clearDraft();
    focusComposer();
  }

  function stopThinking() {
    if (!activeDraft) return;
    teamStore.stopDraftThinking(activeDraft.id);
  }

  function draftRuntimeLabel(draft: PersonaBuilderDraft): string {
    return personaRuntimeLabel(
      {
        id: 'draft',
        name: draft.name,
        role: draft.role,
        initials: draft.initials ?? '',
        accent: draft.accent ?? '#5e6ad2',
        avatar: draft.avatar,
        status: 'online',
        systemPrompt: draft.systemPrompt,
        enabled: draft.enabled,
        scheduleMinutes: draft.scheduleMinutes,
        cronExpr: null,
        eventSubscriptions: [],
        sources: draft.sources,
        lastRunAt: null,
        isBuiltin: false,
        runtime: draft.runtime,
        agentId: draft.agentId,
        model: draft.model,
        routingMode: 'auto',
        workspaceDir: '',
        lastError: null
      },
      store.agents
    );
  }

  function runtimeTone(runtime: PersonaRuntime): BadgeTone {
    if (runtime === 'acp') return 'accent';
    if (runtime === 'cursor') return 'warning';
    return 'neutral';
  }

  // The backend emits and matches the literal "Create this persona" chip, so only its label is renamed.
  function isCreateChip(chip: string): boolean {
    return chip.toLowerCase().includes('create this persona');
  }

  function scheduleText(minutes: number): string {
    const fmt = formatScheduleInterval(minutes);
    return fmt ? `Every ${fmt}` : 'Manual';
  }

  async function createFromDraft(draft: PersonaBuilderDraft) {
    if (!activeDraft || creating || createdPersona) return;
    await teamStore.createPersonaFromDraft(activeDraft.id, draft);
  }

  function sendMessage(rawText: string): boolean {
    const text = rawText.trim();
    if (!text || thinking || creating) return false;
    void teamStore.sendBuilderMessage(text, activeDraftId).then(focusComposer);
    return true;
  }

  function retryLastPrompt() {
    if (!activeDraft) return;
    void teamStore.retryBuilderDraft(activeDraft.id);
  }

  function openCreatedPersona(persona: TeamPersona) {
    teamStore.closePersonaBuilder();
    store.openTeam(persona.id);
  }
</script>

{#snippet copyAction(entry: BotDraftEntry)}
  <div class="msg-actions" role="group" aria-label="Message actions">
    <button
      type="button"
      class="act-btn"
      onclick={() => void copyEntry(entry)}
      title={copiedId === entry.id ? 'Copied' : 'Copy'}
      aria-label={copiedId === entry.id ? 'Message copied' : 'Copy message'}
    >
      {#if copiedId === entry.id}
        <Check size={13} aria-hidden="true" />
      {:else}
        <Copy size={13} aria-hidden="true" />
      {/if}
    </button>
  </div>
{/snippet}

<div class="builder-panel">
  <div class="builder-scroll" bind:this={scrollEl}>
    <header class="builder-header" aria-labelledby="persona-builder-heading">
      {#if canGoBack && onBack}
        <IconButton ariaLabel="Back to all bots" size="sm" onclick={onBack}>
          <ArrowLeft size={14} aria-hidden="true" />
        </IconButton>
      {/if}
      {#if currentDraft}
        <RobotAvatar
          avatar={currentDraft.avatar}
          name={currentDraft.name}
          initials={currentDraft.initials ?? undefined}
          accent={currentDraft.accent ?? '#5e6ad2'}
          size={20}
          rounded="rounded"
        />
      {:else}
        <span class="bh-icon" aria-hidden="true">
          <Sparkles size={12} />
        </span>
      {/if}
      <h1 id="persona-builder-heading" class="bh-title">
        {activeDraft ? draftDisplayName(activeDraft) : 'New Bot'}
      </h1>
      {#if activeDraft && !createdPersona}
        <Badge tone="warning" size="xs" pill>Draft</Badge>
      {/if}
      {#if headerSubtitle}
        <span class="bh-sub" title={headerSubtitle}>{headerSubtitle}</span>
      {/if}
      <div class="bh-actions">
        {#if activeDraft && !createdPersona}
          <Button
            variant="ghost"
            size="sm"
            onclick={() => void discardCurrentDraft()}
            disabled={creating}
            title="Discard this draft bot"
          >
            <Trash2 size={12} aria-hidden="true" />
            <span>Discard draft</span>
          </Button>
        {:else if createdPersona}
          <Button
            variant="ghost"
            size="sm"
            onclick={() => void startNewDraft()}
            title="Start a fresh bot chat"
          >
            <RotateCcw size={12} aria-hidden="true" />
            <span>Start over</span>
          </Button>
        {/if}
        {#if onOpenManualForm}
          <Button
            variant="ghost"
            size="sm"
            aria-haspopup="dialog"
            onclick={() => onOpenManualForm?.(currentDraft, activeDraft?.id ?? null)}
            title="Configure bot fields manually"
          >
            <SlidersHorizontal size={12} aria-hidden="true" />
            <span>Manual form</span>
          </Button>
        {/if}
      </div>
    </header>

    <div class="messages-body">
      <div class="messages-inner" bind:this={transcriptEl}>
        <article class="msg-row" aria-label="Bot Builder welcome">
          <div class="msg-body">
            <div class="msg-content-col">
              <MessageMarkdown content={WELCOME_MESSAGE} messageId="builder-welcome" />
            </div>
          </div>
        </article>

        <!-- Only the exchanged messages are live: the static welcome, suggestion chips and draft-card
             re-renders must not be re-announced. -->
        <div
          class="builder-log"
          role="log"
          aria-label="Bot builder conversation"
          aria-relevant="additions"
        >
          {#each entries as entry, idx (entry.id)}
            {@const isLast = idx === entries.length - 1}
            {@const isLatestDraft =
              entry.role === 'assistant' && Boolean(entry.draft) && !createdPersona && isLast}
            {#if entry.role === 'user'}
              <article class="msg-row user" class:last-row={isLast} aria-label="Your message">
                <div class="msg-body">
                  <div class="msg-content-col">
                    <UserMessageBubble content={entry.content} />
                  </div>
                  <div class="msg-footer">
                    {@render copyAction(entry)}
                  </div>
                </div>
              </article>
            {:else}
              <article class="msg-row" class:last-row={isLast} aria-label="Bot Builder message">
                <div class="msg-body">
                  <div class="msg-content-col">
                    <MessageMarkdown content={entry.content} messageId={entry.id} />

                    {#if isLatestDraft && entry.draft}
                      {@const draft = entry.draft}
                      <section class="bot-card" aria-label={`Bot draft: ${draft.name}`}>
                        <div class="card-top">
                          <RobotAvatar
                            avatar={draft.avatar}
                            name={draft.name}
                            initials={draft.initials ?? undefined}
                            accent={draft.accent ?? '#5e6ad2'}
                            size={36}
                            rounded="rounded"
                          />
                          <div class="card-id">
                            <div class="card-name-row">
                              <span class="card-name">{draft.name}</span>
                              <Badge pill>{draft.role}</Badge>
                            </div>
                            <div class="card-meta">
                              <Badge tone={runtimeTone(draft.runtime)}>
                                {#if draft.runtime === 'llm'}
                                  <Cloud size={11} aria-hidden="true" />
                                {:else}
                                  <Bot size={11} aria-hidden="true" />
                                {/if}
                                {draftRuntimeLabel(draft)}
                              </Badge>
                              <Badge>
                                <Clock size={11} aria-hidden="true" />
                                {scheduleText(draft.scheduleMinutes)}
                              </Badge>
                              {#if draft.model}
                                <Badge mono>
                                  <Cpu size={11} aria-hidden="true" />
                                  {draft.model}
                                </Badge>
                              {/if}
                              {#if draft.sources.length > 0}
                                <Badge title={draft.sources.join(', ')}>
                                  Sources: {draft.sources.join(', ')}
                                </Badge>
                              {/if}
                            </div>
                          </div>
                        </div>

                        {#if draft.systemPrompt}
                          <details class="card-prompt">
                            <summary>System instructions</summary>
                            <p>{draft.systemPrompt}</p>
                          </details>
                        {/if}

                        <div class="card-actions">
                          <Button
                            variant="primary"
                            size="sm"
                            loading={creating}
                            disabled={thinking}
                            onclick={() => void createFromDraft(draft)}
                          >
                            {#if !creating}
                              <UserPlus size={12} aria-hidden="true" />
                            {/if}
                            <span>{creating ? 'Creating…' : `Create ${draft.name}`}</span>
                          </Button>
                          {#if onOpenManualForm}
                            <Button
                              variant="secondary"
                              size="sm"
                              disabled={creating}
                              onclick={() => onOpenManualForm?.(draft, activeDraft?.id ?? null)}
                            >
                              <Pencil size={11} aria-hidden="true" />
                              <span>Edit details</span>
                            </Button>
                          {/if}
                        </div>
                      </section>
                    {/if}

                    {#if entry.createdPersona}
                      {@const persona = entry.createdPersona}
                      <section class="bot-card" aria-label={`Created bot: ${persona.name}`}>
                        <div class="card-top">
                          <RobotAvatar
                            avatar={persona.avatar}
                            personaId={persona.id}
                            name={persona.name}
                            initials={persona.initials}
                            accent={persona.accent}
                            size={36}
                            rounded="rounded"
                          />
                          <div class="card-id">
                            <div class="card-name-row">
                              <span class="card-name">{persona.name}</span>
                              <Badge pill>{persona.role}</Badge>
                              <Badge tone="success" pill>
                                <CheckCircle2 size={11} aria-hidden="true" />
                                Added to Bots
                              </Badge>
                            </div>
                            <div class="card-meta">
                              <Badge tone={runtimeTone(persona.runtime)}>
                                {#if persona.runtime === 'llm'}
                                  <Cloud size={11} aria-hidden="true" />
                                {:else}
                                  <Bot size={11} aria-hidden="true" />
                                {/if}
                                {personaRuntimeLabel(persona, store.agents)}
                              </Badge>
                              <Badge>
                                <Clock size={11} aria-hidden="true" />
                                {scheduleText(persona.scheduleMinutes)}
                              </Badge>
                            </div>
                          </div>
                        </div>

                        <div class="card-actions">
                          <Button variant="primary" size="sm" onclick={() => openCreatedPersona(persona)}>
                            <span>Open {persona.name}</span>
                            <ArrowUpRight size={12} aria-hidden="true" />
                          </Button>
                          <Button variant="secondary" size="sm" onclick={() => void startNewDraft()}>
                            <Plus size={12} aria-hidden="true" />
                            <span>Create another</span>
                          </Button>
                        </div>
                      </section>
                    {/if}
                  </div>
                  <div class="msg-footer quiet">
                    {@render copyAction(entry)}
                  </div>
                </div>
              </article>
            {/if}
          {/each}
        </div>

        {#if thinking || creating}
          <div class="msg-row status-row">
            <StreamingStatusRow
              label={creating ? 'Creating your bot' : 'Designing your bot'}
              startedAt={statusStartedAt}
              expandable={false}
            />
          </div>
        {/if}

        {#if activeSuggestions.length > 0}
          <div class="suggestion-bar" role="group" aria-label="Suggested replies">
            {#each activeSuggestions as chip (chip)}
              <button
                type="button"
                class="suggestion-chip"
                class:create-chip={isCreateChip(chip)}
                onclick={() => sendMessage(chip)}
              >
                {#if isCreateChip(chip)}
                  <Check size={11} aria-hidden="true" />
                {/if}
                <span>{isCreateChip(chip) ? 'Create this bot' : chip}</span>
              </button>
            {/each}
          </div>
        {/if}

        {#if errorText}
          <div class="builder-notice error" role="alert">
            <p class="notice-text">{errorText}</p>
            {#if canRetry}
              <Button variant="secondary" size="sm" onclick={retryLastPrompt}>
                <RotateCcw size={12} aria-hidden="true" />
                <span>Retry</span>
              </Button>
            {/if}
          </div>
        {:else if canRetry}
          <div class="builder-notice">
            <p class="notice-text">Draft interrupted before the builder replied.</p>
            <Button variant="secondary" size="sm" onclick={retryLastPrompt}>
              <RotateCcw size={12} aria-hidden="true" />
              <span>Continue shaping</span>
            </Button>
          </div>
        {/if}
      </div>
    </div>

    <div class="composer-dock" bind:this={dockEl}>
      <ScrollToBottomPill visible={showJumpPill} onclick={jumpToLatest} />
      <div class="composer-dock-inner">
        <ChatComposer
          bind:this={composerRef}
          mode="bot"
          draftKey={composerDraftKey}
          placeholder={composerPlaceholder}
          ariaLabel="Describe or refine your new bot"
          onSubmit={sendMessage}
          busy={creating}
          streaming={thinking}
          onStop={stopThinking}
          disabled={creating}
        />
      </div>
    </div>
  </div>
</div>

<style>
  .builder-panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    min-width: 0;
    flex: 1;
    background: var(--bg-chat);
  }

  .builder-scroll {
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow-y: auto;
    overflow-x: hidden;
    overscroll-behavior-x: none;
    display: flex;
    flex-direction: column;
  }

  /* --- Header: mirrors ChatView's .chat-header --- */

  .builder-header {
    position: sticky;
    top: 0;
    z-index: 15;
    flex: none;
    min-height: 44px;
    min-width: 0;
    padding: 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    gap: 8px;
    background: var(--bg-chat);
  }

  .bh-icon {
    width: 20px;
    height: 20px;
    border-radius: 6px;
    background: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .bh-title {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: -0.015em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .bh-sub {
    min-width: 0;
    flex: 1 1 0;
    font-size: 12px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bh-actions {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  /* --- Transcript: mirrors ChatView's .messages-body / MessageItem geometry --- */

  .messages-body {
    flex: 1 0 auto;
    min-width: 0;
    padding: 10px 20px 14px;
  }

  .messages-inner {
    width: 100%;
    max-width: 760px;
    min-width: 0;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }

  .builder-log {
    display: flex;
    flex-direction: column;
  }

  .msg-row {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    max-width: 100%;
    padding: 4px 0;
  }

  /* The welcome row always precedes, so every user message opens a new turn. */
  .msg-row.user {
    align-items: flex-end;
    padding-top: 20px;
  }

  .msg-body {
    position: relative;
    width: 100%;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .msg-content-col {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
    width: 100%;
  }

  .msg-row.user .msg-body {
    flex-direction: row-reverse;
    align-items: flex-end;
    justify-content: flex-start;
    gap: 6px;
  }

  .msg-row.user .msg-content-col {
    width: auto;
    max-width: min(620px, calc(100% - 96px));
    align-items: flex-end;
  }

  .msg-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
    opacity: 0;
    transition: opacity var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-row.user .msg-footer {
    min-height: 0;
    flex-shrink: 0;
  }

  .msg-row:hover .msg-footer,
  .msg-row:focus-within .msg-footer,
  .msg-row.last-row .msg-footer {
    opacity: 1;
  }

  @media (hover: none) {
    .msg-footer {
      opacity: 1;
    }
  }

  .msg-actions {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .act-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .act-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .act-btn:hover,
  .act-btn:focus-visible {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .status-row {
    padding-top: 8px;
  }

  /* --- Draft / created bot card --- */

  .bot-card {
    padding: 12px 14px;
    border-radius: var(--radius-lg, 12px);
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .card-top {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .card-id {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .card-name-row,
  .card-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .card-meta {
    gap: 5px;
  }

  .card-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: -0.01em;
  }

  .card-prompt {
    font-size: 12px;
    color: var(--text-secondary);
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
  }

  .card-prompt summary {
    cursor: pointer;
    font-weight: 500;
    color: var(--text-muted);
    user-select: none;
  }

  .card-prompt summary:hover {
    color: var(--text-primary);
  }

  .card-prompt p {
    margin: 6px 0 0;
    white-space: pre-wrap;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  /* --- Suggestion chips --- */

  .suggestion-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
    padding-top: 12px;
  }

  .suggestion-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 11px;
    border-radius: 999px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition:
      background-color var(--motion-fast, 120ms) ease,
      color var(--motion-fast, 120ms) ease;
  }

  .suggestion-chip:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .suggestion-chip:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .suggestion-chip.create-chip {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .suggestion-chip.create-chip:hover {
    background: var(--accent-color);
    color: var(--text-on-accent);
  }

  .builder-notice {
    margin-top: 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 6px 6px 11px;
    border-radius: var(--radius-md, 8px);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 12px;
  }

  .builder-notice.error {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .notice-text {
    flex: 1;
    min-width: 0;
    margin: 0;
    padding: 3px 0;
    overflow-wrap: anywhere;
  }

  /* --- Composer dock: mirrors ChatView's .composer-dock --- */

  .composer-dock {
    position: sticky;
    bottom: 0;
    z-index: 25;
    padding: 6px 20px 12px;
    flex-shrink: 0;
    min-width: 0;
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
</style>
