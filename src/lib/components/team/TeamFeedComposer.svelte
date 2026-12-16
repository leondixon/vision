<script lang="ts">
  import { Send, Zap } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import type { TeamPersona } from '../../teamTypes';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { Badge, Button } from '../ui';
  import { TRIGGER_STATUS_LABELS, TRIGGER_STATUS_TONES, errorMessage, triggerSummary } from './teamPanelFormat';

  interface Props {
    selectedPersona: TeamPersona | undefined;
    /** Owned by the parent so an unsent message survives the persona builder replacing the feed. */
    draft: string;
  }

  let { selectedPersona, draft = $bindable() }: Props = $props();

  let sending = $state(false);

  const selectedRunning = $derived(
    selectedPersona ? teamStore.isPersonaRunning(selectedPersona.id) : false
  );
  const runningPersonas = $derived(teamStore.personas.filter((p) => teamStore.isPersonaRunning(p.id)));
  const replyPersona = $derived(teamStore.getPersona(teamStore.replyPendingPersonaId));
  const activityText = $derived.by(() => {
    if (replyPersona) return `${replyPersona.name} is typing…`;
    if (selectedPersona) {
      return selectedRunning ? `${selectedPersona.name} is working…` : '';
    }
    if (runningPersonas.length === 1) return `${runningPersonas[0].name} is working…`;
    if (runningPersonas.length > 1) return `${runningPersonas.length} teammates are working…`;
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

  const placeholder = $derived(
    selectedPersona ? `Message ${selectedPersona.name} (${selectedPersona.role})…` : 'Message your team…'
  );

  async function handleSend() {
    const trimmed = draft.trim();
    if (!trimmed || sending) return;
    sending = true;
    draft = '';
    try {
      await teamStore.sendUserMessage(trimmed);
    } catch (err) {
      draft = trimmed;
      store.showToast(errorMessage(err, 'Message failed to send'), { variant: 'error' });
    } finally {
      sending = false;
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      void handleSend();
    }
  }
</script>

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
      <span class="activity-avatar" aria-hidden="true">··</span>
    {/if}
    <span class="typing-dots" aria-hidden="true"><span></span><span></span><span></span></span>
    <span class="activity-text">{activityText}</span>
  {:else if triggerActivity}
    <span class="trigger-activity" data-status={triggerActivity.status}>
      <Zap size={11} aria-hidden="true" />
      <span class="trigger-text">
        {#if triggerActivityPersona && !selectedPersona}{triggerActivityPersona.name} · {/if}{triggerSummary(triggerActivity)}
      </span>
      <Badge size="xs" pill tone={TRIGGER_STATUS_TONES[triggerActivity.status]}>
        {TRIGGER_STATUS_LABELS[triggerActivity.status]}
      </Badge>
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
    {selectedPersona ? `Message ${selectedPersona.name}` : 'Message your AI team'}
  </label>
  <textarea
    id="team-composer-input"
    rows="1"
    spellcheck="true"
    {placeholder}
    aria-describedby="team-composer-hint"
    bind:value={draft}
    onkeydown={handleKeydown}
  ></textarea>
  <span id="team-composer-hint" class="sr-only">Press Enter to send, Shift+Enter for a new line.</span>
  <Button
    type="submit"
    variant="primary"
    class="send-btn"
    disabled={draft.trim().length === 0 || sending}
    aria-busy={sending}
    aria-label={selectedPersona ? `Send message to ${selectedPersona.name}` : 'Send message to team'}
    title="Send (Enter)"
  >
    <Send size={13} aria-hidden="true" />
  </Button>
</form>

<style>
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

  .activity-avatar {
    width: 18px;
    height: 18px;
    border-radius: 5px;
    background: var(--accent-color);
    color: #ffffff;
    font-size: 8.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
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

  .trigger-activity {
    --tone: var(--accent-text);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--text-secondary);
  }

  .trigger-activity[data-status='done'] {
    --tone: var(--success);
  }

  .trigger-activity[data-status='failed'] {
    --tone: var(--danger);
  }

  .trigger-activity > :global(svg) {
    color: var(--tone);
    flex-shrink: 0;
  }

  .trigger-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .team-composer {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    padding-top: 10px;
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

  .team-composer :global(.send-btn) {
    width: 32px;
    height: 32px;
    padding: 0;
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

  @media (prefers-reduced-motion: reduce) {
    .typing-dots span {
      animation: none;
    }
  }
</style>
