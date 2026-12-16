<script lang="ts">
  import { Zap } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import type { TeamPersona } from '../../teamTypes';
  import ChatComposer from '../ChatComposer.svelte';
  import { Badge } from '../ui';
  import { TRIGGER_STATUS_LABELS, TRIGGER_STATUS_TONES, errorMessage, triggerSummary } from './teamPanelFormat';

  interface Props {
    selectedPersona: TeamPersona | undefined;
    onSent?: () => void;
  }

  let { selectedPersona, onSent }: Props = $props();

  let sending = $state(false);
  let stopping = $state(false);

  const selectedRunning = $derived(
    selectedPersona ? teamStore.isPersonaRunning(selectedPersona.id) : false
  );

  const triggerActivity = $derived.by(() => {
    const t = teamStore.latestTriggerActivity;
    if (!t) return null;
    if (selectedPersona && t.personaId !== selectedPersona.id) return null;
    return t;
  });
  const triggerActivityPersona = $derived(teamStore.getPersona(triggerActivity?.personaId));

  const draftKey = $derived(selectedPersona ? `team:${selectedPersona.id}` : 'team:all');
  const placeholder = $derived(
    selectedPersona ? `Message ${selectedPersona.name} (${selectedPersona.role})…` : 'Message your team…'
  );
  const ariaLabel = $derived(selectedPersona ? `Message ${selectedPersona.name}` : 'Message your AI team');

  async function handleSubmit(text: string): Promise<boolean> {
    const trimmed = text.trim();
    if (!trimmed || sending) return false;
    sending = true;
    try {
      await teamStore.sendUserMessage(trimmed);
      return true;
    } catch (err) {
      store.showToast(errorMessage(err, 'Message failed to send'), { variant: 'error' });
      return false;
    } finally {
      sending = false;
    }
  }

  async function handleStop() {
    const target = selectedPersona;
    if (!target || stopping) return;
    stopping = true;
    try {
      const stopped = await teamStore.stopPersona(target.id);
      store.showToast(stopped ? `Stopped ${target.name}` : `${target.name} was not running`);
    } catch (err) {
      store.showToast(errorMessage(err, `Failed to stop ${target.name}`), { variant: 'error' });
    } finally {
      stopping = false;
    }
  }
</script>

<div class="team-composer">
  {#if triggerActivity}
    <div class="trigger-strip" role="status" data-status={triggerActivity.status}>
      <Zap size={11} aria-hidden="true" />
      <span class="trigger-text">
        {#if triggerActivityPersona && !selectedPersona}{triggerActivityPersona.name} · {/if}{triggerSummary(triggerActivity)}
      </span>
      <Badge size="xs" pill tone={TRIGGER_STATUS_TONES[triggerActivity.status]}>
        {TRIGGER_STATUS_LABELS[triggerActivity.status]}
      </Badge>
    </div>
  {/if}

  <!-- The 'all' view has no single run to stop, so a running teammate never blocks sending there. -->
  <ChatComposer
    mode="bot"
    {draftKey}
    {placeholder}
    {ariaLabel}
    busy={sending}
    streaming={selectedRunning}
    onStop={selectedPersona && selectedRunning ? () => void handleStop() : undefined}
    onSubmit={handleSubmit}
    {onSent}
  />
</div>

<style>
  .team-composer {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .trigger-strip {
    --tone: var(--accent-text);
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 0 6px;
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .trigger-strip[data-status='done'] {
    --tone: var(--success);
  }

  .trigger-strip[data-status='failed'] {
    --tone: var(--danger);
  }

  .trigger-strip > :global(svg) {
    color: var(--tone);
    flex-shrink: 0;
  }

  .trigger-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
