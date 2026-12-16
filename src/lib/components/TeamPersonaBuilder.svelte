<script lang="ts">
  import {
    ArrowLeft,
    ArrowUpRight,
    Bot,
    Check,
    CheckCircle2,
    Clock,
    Cloud,
    Cpu,
    Pencil,
    Plus,
    RotateCcw,
    Send,
    SlidersHorizontal,
    Sparkles,
    Square,
    Trash2,
    UserPlus
  } from 'lucide-svelte';
  import { tick } from 'svelte';
  import { draftDisplayName } from '../botDrafts';
  import { renderMarkdown } from '../markdown';
  import { store } from '../stores/app.svelte';
  import { teamStore } from '../stores/team.svelte';
  import { formatScheduleInterval, personaRuntimeLabel } from '../teamDisplay';
  import type { PersonaBuilderDraft, TeamPersona } from '../teamTypes';
  import RobotAvatar from './RobotAvatar.svelte';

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

  let freshInputText = $state('');
  let scrollEl = $state<HTMLDivElement | null>(null);
  let composerEl = $state<HTMLTextAreaElement | null>(null);

  const activeDraft = $derived(teamStore.activeDraft);
  const entries = $derived(activeDraft?.entries ?? []);
  const currentDraft = $derived(activeDraft?.currentDraft ?? null);
  const createdPersona = $derived(activeDraft?.createdPersona ?? null);
  const thinking = $derived(activeDraft?.thinking ?? false);
  const creating = $derived(activeDraft?.creating ?? false);
  const errorText = $derived(activeDraft?.errorText ?? null);
  const inputText = $derived(activeDraft ? activeDraft.inputText : freshInputText);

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

  function setInputText(value: string) {
    if (activeDraft) {
      teamStore.updateDraftInput(activeDraft.id, value);
    } else {
      freshInputText = value;
    }
  }

  async function scrollToBottom() {
    await tick();
    if (scrollEl) {
      scrollEl.scrollTop = scrollEl.scrollHeight;
    }
  }

  $effect(() => {
    void activeDraft?.id;
    void entries.length;
    void thinking;
    void creating;
    void scrollToBottom();
  });

  function discardCurrentDraft() {
    if (activeDraft) {
      teamStore.discardDraft(activeDraft.id);
    }
    freshInputText = '';
    requestAnimationFrame(() => composerEl?.focus());
  }

  function startNewDraft() {
    teamStore.openPersonaBuilder();
    freshInputText = '';
    requestAnimationFrame(() => composerEl?.focus());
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
        sources: draft.sources,
        lastRunAt: null,
        isBuiltin: false,
        runtime: draft.runtime,
        agentId: draft.agentId,
        model: draft.model,
        workspaceDir: '',
        lastError: null
      },
      store.agents
    );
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
    await scrollToBottom();
  }

  async function sendMessage(rawText?: string) {
    const fromComposer = rawText === undefined;
    const text = (rawText ?? inputText).trim();
    if (!text || thinking || creating) return;

    const targetDraftId = activeDraft?.id ?? null;
    if (fromComposer && !targetDraftId) {
      freshInputText = '';
    }

    await teamStore.sendBuilderMessage(text, targetDraftId, { clearInput: fromComposer });
    requestAnimationFrame(() => composerEl?.focus());
  }

  function retryLastPrompt() {
    if (!activeDraft) return;
    void teamStore.retryBuilderDraft(activeDraft.id);
  }

  function handleComposerKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void sendMessage();
    }
  }

  function openCreatedPersona(persona: TeamPersona) {
    teamStore.closePersonaBuilder();
    store.openTeam(persona.id);
  }
</script>

<div class="builder-panel">
  <div class="builder-scroll" bind:this={scrollEl}>
    <div class="builder-column">
      <header class="builder-header" aria-labelledby="persona-builder-heading">
        <div class="bh-main">
          {#if canGoBack && onBack}
            <button
              type="button"
              class="tool-btn icon-only"
              onclick={onBack}
              aria-label="Back to all bots"
              title="Back to all bots"
            >
              <ArrowLeft size={13} aria-hidden="true" />
            </button>
          {/if}
          {#if currentDraft}
            <RobotAvatar
              avatar={currentDraft.avatar}
              name={currentDraft.name}
              initials={currentDraft.initials ?? undefined}
              accent={currentDraft.accent ?? '#5e6ad2'}
              size={36}
              rounded="rounded"
            />
          {:else}
            <span class="bh-icon" aria-hidden="true">
              <Sparkles size={16} />
            </span>
          {/if}
          <div class="bh-text">
            <div class="bh-title-row">
              <h1 id="persona-builder-heading" class="bh-title">
                {activeDraft ? draftDisplayName(activeDraft) : 'New Bot'}
              </h1>
              {#if activeDraft && !createdPersona}
                <span class="draft-pill">Draft</span>
              {/if}
            </div>
            <p class="bh-sub">
              {#if thinking}
                Shaping your bot — safe to switch back to a chat while it works.
              {:else if currentDraft && !createdPersona}
                {currentDraft.role} — refine together in chat, then create.
              {:else}
                Describe the bot you want — refine together in chat, then create.
              {/if}
            </p>
          </div>
        </div>
        <div class="bh-actions">
          {#if activeDraft && !createdPersona}
            <button
              type="button"
              class="tool-btn"
              onclick={discardCurrentDraft}
              disabled={creating}
              title="Discard this draft bot"
            >
              <Trash2 size={12} aria-hidden="true" />
              <span>Discard draft</span>
            </button>
          {:else if createdPersona}
            <button
              type="button"
              class="tool-btn"
              onclick={startNewDraft}
              title="Start a fresh bot chat"
            >
              <RotateCcw size={12} aria-hidden="true" />
              <span>Start over</span>
            </button>
          {/if}
          {#if onOpenManualForm}
            <button
              type="button"
              class="tool-btn"
              aria-haspopup="dialog"
              onclick={() => onOpenManualForm?.(currentDraft, activeDraft?.id ?? null)}
              title="Configure bot fields manually"
            >
              <SlidersHorizontal size={12} aria-hidden="true" />
              <span>Manual form</span>
            </button>
          {/if}
        </div>
      </header>

      <div class="builder-feed">
        <article class="msg-row assistant-row" aria-label="Bot Builder welcome">
          <div class="builder-avatar" aria-hidden="true">
            <Sparkles size={13} />
          </div>
          <div class="msg-body">
            <div class="msg-meta">
              <span class="msg-author">Bot Builder</span>
            </div>
            <div class="msg-text">
              Tell me about the bot you'd like to add — what should they watch, review, or help you
              with? We'll shape their role, instructions, runtime, and schedule together, and create them
              as soon as they feel right.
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
          {@const isLatestDraft =
            entry.role === 'assistant' &&
            Boolean(entry.draft) &&
            !createdPersona &&
            idx === entries.length - 1}
          {#if entry.role === 'user'}
            <div class="msg-row user-row">
              <div class="user-bubble">
                <div class="msg-meta user-meta">
                  <span class="msg-author">You</span>
                </div>
                <p class="user-text">{entry.content}</p>
              </div>
            </div>
          {:else}
            <article class="msg-row assistant-row" aria-label="Bot Builder message">
              <div class="builder-avatar" aria-hidden="true">
                <Sparkles size={13} />
              </div>
              <div class="msg-body">
                <div class="msg-meta">
                  <span class="msg-author">Bot Builder</span>
                </div>
                <div class="msg-text md-content selectable">
                  {@html renderMarkdown(entry.content)}
                </div>

                {#if isLatestDraft && entry.draft}
                  {@const draft = entry.draft}
                  <section class="draft-card" aria-label={`Bot draft: ${draft.name}`}>
                    <div class="draft-top">
                      <RobotAvatar
                        avatar={draft.avatar}
                        name={draft.name}
                        initials={draft.initials ?? undefined}
                        accent={draft.accent ?? '#5e6ad2'}
                        size={38}
                        rounded="rounded"
                      />
                      <div class="draft-id">
                        <div class="draft-name-row">
                          <span class="draft-name">{draft.name}</span>
                          <span class="role-badge">{draft.role}</span>
                        </div>
                        <div class="draft-chips">
                          <span class="meta-chip" data-runtime={draft.runtime}>
                            {#if draft.runtime === 'llm'}
                              <Cloud size={11} aria-hidden="true" />
                            {:else}
                              <Bot size={11} aria-hidden="true" />
                            {/if}
                            {draftRuntimeLabel(draft)}
                          </span>
                          <span class="meta-chip">
                            <Clock size={11} aria-hidden="true" />
                            {scheduleText(draft.scheduleMinutes)}
                          </span>
                          {#if draft.model}
                            <span class="meta-chip">
                              <Cpu size={11} aria-hidden="true" />
                              {draft.model}
                            </span>
                          {/if}
                          {#if draft.sources.length > 0}
                            <span class="meta-chip">
                              Sources: {draft.sources.join(', ')}
                            </span>
                          {/if}
                        </div>
                      </div>
                    </div>

                    {#if draft.systemPrompt}
                      <details class="draft-prompt">
                        <summary>System instructions</summary>
                        <p>{draft.systemPrompt}</p>
                      </details>
                    {/if}

                    <div class="draft-actions">
                      <button
                        type="button"
                        class="card-btn primary"
                        disabled={creating || thinking}
                        aria-busy={creating}
                        onclick={() => void createFromDraft(draft)}
                      >
                        <UserPlus size={12} aria-hidden="true" />
                        <span>{creating ? 'Creating…' : `Create ${draft.name}`}</span>
                      </button>
                      {#if onOpenManualForm}
                        <button
                          type="button"
                          class="card-btn secondary"
                          disabled={creating}
                          onclick={() => onOpenManualForm?.(draft, activeDraft?.id ?? null)}
                        >
                          <Pencil size={11} aria-hidden="true" />
                          <span>Edit details</span>
                        </button>
                      {/if}
                    </div>
                  </section>
                {/if}

                {#if entry.createdPersona}
                  {@const persona = entry.createdPersona}
                  <section class="draft-card created" aria-label={`Created bot: ${persona.name}`}>
                    <div class="draft-top">
                      <RobotAvatar
                        avatar={persona.avatar}
                        personaId={persona.id}
                        name={persona.name}
                        initials={persona.initials}
                        accent={persona.accent}
                        size={38}
                        rounded="rounded"
                      />
                      <div class="draft-id">
                        <div class="draft-name-row">
                          <span class="draft-name">{persona.name}</span>
                          <span class="role-badge">{persona.role}</span>
                          <span class="created-pill">
                            <CheckCircle2 size={11} aria-hidden="true" />
                            Added to Bots
                          </span>
                        </div>
                        <div class="draft-chips">
                          <span class="meta-chip" data-runtime={persona.runtime}>
                            {#if persona.runtime === 'llm'}
                              <Cloud size={11} aria-hidden="true" />
                            {:else}
                              <Bot size={11} aria-hidden="true" />
                            {/if}
                            {personaRuntimeLabel(persona, store.agents)}
                          </span>
                          <span class="meta-chip">
                            <Clock size={11} aria-hidden="true" />
                            {scheduleText(persona.scheduleMinutes)}
                          </span>
                        </div>
                      </div>
                    </div>

                    <div class="draft-actions">
                      <button
                        type="button"
                        class="card-btn primary"
                        onclick={() => openCreatedPersona(persona)}
                      >
                        <span>Open {persona.name}</span>
                        <ArrowUpRight size={12} aria-hidden="true" />
                      </button>
                      <button type="button" class="card-btn secondary" onclick={startNewDraft}>
                        <Plus size={12} aria-hidden="true" />
                        <span>Create another</span>
                      </button>
                    </div>
                  </section>
                {/if}
              </div>
            </article>
          {/if}
        {/each}
        </div>

        {#if activeSuggestions.length > 0}
          <div class="suggestion-bar" role="group" aria-label="Suggested replies">
            {#each activeSuggestions as chip (chip)}
              <button
                type="button"
                class="suggestion-chip"
                class:create-chip={isCreateChip(chip)}
                onclick={() => void sendMessage(chip)}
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
          <div class="builder-error-row" role="alert">
            <p class="builder-error">{errorText}</p>
            {#if canRetry}
              <button type="button" class="tool-btn" onclick={retryLastPrompt}>
                <RotateCcw size={11} aria-hidden="true" />
                <span>Retry</span>
              </button>
            {/if}
          </div>
        {:else if canRetry}
          <div class="retry-row">
            <span class="retry-hint">Draft interrupted before the builder replied.</span>
            <button type="button" class="tool-btn" onclick={retryLastPrompt}>
              <RotateCcw size={11} aria-hidden="true" />
              <span>Continue shaping</span>
            </button>
          </div>
        {/if}
      </div>
    </div>
  </div>

  <div class="builder-bottom">
    <div class="builder-column">
      <div class="activity-row" class:active={thinking || creating} role="status" aria-live="polite">
        {#if thinking}
          <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
          <span class="activity-text">Shaping your bot…</span>
        {:else if creating}
          <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
          <span class="activity-text">Creating bot…</span>
        {/if}
      </div>

      <form
        class="builder-composer"
        onsubmit={(e) => {
          e.preventDefault();
          void sendMessage();
        }}
      >
        <label for="persona-builder-input" class="sr-only">Describe or refine your new bot</label>
        <textarea
          id="persona-builder-input"
          bind:this={composerEl}
          rows="1"
          placeholder={currentDraft && !createdPersona
            ? `Refine ${currentDraft.name} (rename, change cadence, add rules, or say "create it")…`
            : 'Describe the bot you want to create…'}
          aria-describedby="persona-builder-hint"
          value={inputText}
          oninput={(e) => setInputText(e.currentTarget.value)}
          onkeydown={handleComposerKeydown}
        ></textarea>
        <span id="persona-builder-hint" class="sr-only">
          Press Enter to send, Shift+Enter for a new line.
        </span>
        {#if thinking}
          <button
            type="button"
            class="send-btn stop"
            onclick={stopThinking}
            aria-label="Stop generating"
            title="Stop"
          >
            <Square size={11} aria-hidden="true" />
          </button>
        {:else}
          <button
            type="submit"
            class="send-btn"
            disabled={inputText.trim().length === 0 || creating}
            aria-label="Send message"
            title="Send (Enter)"
          >
            <Send size={13} aria-hidden="true" />
          </button>
        {/if}
      </form>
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
    overflow-y: auto;
  }

  .builder-column {
    width: 100%;
    max-width: 820px;
    margin: 0 auto;
    padding: 0 28px;
    box-sizing: border-box;
  }

  .builder-scroll .builder-column {
    padding-top: 28px;
    padding-bottom: 24px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .builder-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 14px;
    border-bottom: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .bh-main {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .bh-icon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .bh-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .bh-title-row {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .bh-title {
    margin: 0;
    font-size: 16px;
    font-weight: 650;
    color: var(--text-strong);
    letter-spacing: -0.01em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .draft-pill {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    background: var(--warning-soft);
    color: var(--warning);
  }

  .bh-sub {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .bh-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .tool-btn {
    height: 28px;
    padding: 0 10px;
    border-radius: 7px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .tool-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .tool-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .tool-btn.icon-only {
    width: 28px;
    padding: 0;
    justify-content: center;
  }

  .builder-feed,
  .builder-log {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .builder-log:empty {
    display: none;
  }

  .msg-row {
    display: flex;
    gap: 10px;
    align-items: flex-start;
  }

  .user-row {
    justify-content: flex-end;
  }

  .user-bubble {
    max-width: 78%;
    padding: 9px 13px;
    border-radius: 12px;
    background: var(--bg-surface);
  }

  .user-meta {
    justify-content: flex-end;
  }

  .user-text {
    margin: 4px 0 0;
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre-wrap;
    word-break: break-word;
  }

  .builder-avatar {
    width: 26px;
    height: 26px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    margin-top: 2px;
  }

  .msg-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .msg-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
  }

  .msg-author {
    font-weight: 600;
    color: var(--text-strong);
  }

  .msg-text {
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-primary);
  }

  .msg-text :global(p) {
    margin: 0 0 6px;
  }

  .msg-text :global(p:last-child) {
    margin-bottom: 0;
  }

  /* --- Live Persona Draft / Created Card --- */

  .draft-card {
    margin-top: 4px;
    padding: 13px 14px;
    border-radius: 11px;
    background: var(--bg-surface);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .draft-card.created {
    background: var(--bg-surface);
  }

  .draft-top {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .draft-id {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .draft-name-row {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .draft-name {
    font-size: 14.5px;
    font-weight: 650;
    color: var(--text-strong);
  }

  .role-badge {
    display: inline-flex;
    align-items: center;
    height: 19px;
    padding: 0 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 550;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .created-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 19px;
    padding: 0 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: var(--success);
    background: rgba(63, 185, 80, 0.12);
  }

  .draft-chips {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 21px;
    padding: 0 7px;
    border-radius: 6px;
    background: var(--bg-chat);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
  }

  .meta-chip[data-runtime='acp'] {
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .meta-chip[data-runtime='cursor'] {
    color: var(--warning);
    background: var(--warning-soft);
  }

  .draft-prompt {
    font-size: 12px;
    color: var(--text-secondary);
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
  }

  .draft-prompt summary {
    cursor: pointer;
    font-weight: 550;
    color: var(--text-muted);
    user-select: none;
  }

  .draft-prompt summary:hover {
    color: var(--text-primary);
  }

  .draft-prompt p {
    margin: 6px 0 0;
    white-space: pre-wrap;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .draft-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 2px;
  }

  .card-btn {
    height: 30px;
    padding: 0 12px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    border: 1px solid transparent;
    transition: background-color 120ms ease, border-color 120ms ease, opacity 120ms ease;
  }

  .card-btn.primary {
    background: var(--accent-color);
    color: #ffffff;
  }

  .card-btn.primary:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  .card-btn.secondary {
    background: var(--bg-chat);
    color: var(--text-primary);
  }

  .card-btn.secondary:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .card-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  /* --- Suggestion Chips --- */

  .suggestion-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
    padding-left: 36px;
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
    transition: background-color 120ms ease, color 120ms ease;
  }

  .suggestion-chip:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .suggestion-chip.create-chip {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .suggestion-chip.create-chip:hover {
    background: var(--accent-color);
    color: #ffffff;
  }

  .builder-error-row,
  .retry-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 11px;
    border-radius: 8px;
    font-size: 12px;
  }

  .builder-error-row {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .builder-error {
    margin: 0;
    flex: 1;
    min-width: 0;
  }

  .retry-row {
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .retry-hint {
    flex: 1;
    min-width: 0;
  }

  /* --- Bottom Composer --- */

  .builder-bottom {
    border-top: 1px solid var(--border-subtle);
    padding: 8px 0 18px;
    background: var(--bg-chat);
  }

  .activity-row {
    min-height: 22px;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 2px 4px;
    opacity: 0;
    transition: opacity 150ms ease;
  }

  .activity-row.active {
    opacity: 1;
  }

  .activity-text {
    font-size: 12px;
    color: var(--text-muted);
  }

  .typing-dots {
    display: inline-flex;
    gap: 3px;
    align-items: center;
  }

  .typing-dots span {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: var(--accent-color);
    animation: builder-bounce 1.2s infinite ease-in-out;
  }

  .typing-dots span:nth-child(2) {
    animation-delay: 0.16s;
  }

  .typing-dots span:nth-child(3) {
    animation-delay: 0.32s;
  }

  @media (prefers-reduced-motion: reduce) {
    .typing-dots span {
      animation: none;
      opacity: 0.6;
    }
  }

  @keyframes builder-bounce {
    0%, 80%, 100% {
      opacity: 0.3;
      transform: translateY(0);
    }
    40% {
      opacity: 1;
      transform: translateY(-2px);
    }
  }

  .builder-composer {
    display: flex;
    align-items: flex-end;
    gap: 8px;
    padding: 8px 10px 8px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
  }

  .builder-composer:focus-within {
    background: var(--bg-surface-hover);
  }

  .builder-composer textarea {
    flex: 1;
    min-height: 24px;
    max-height: 140px;
    resize: none;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 13.5px;
    line-height: 1.45;
    outline: none;
    padding: 2px 0;
  }

  .builder-composer textarea::placeholder {
    color: var(--text-muted);
  }

  .send-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    border: none;
    background: var(--accent-color);
    color: #ffffff;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
    transition: opacity 120ms ease, filter 120ms ease;
  }

  .send-btn:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  .send-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .send-btn.stop {
    background: var(--danger);
  }
</style>
