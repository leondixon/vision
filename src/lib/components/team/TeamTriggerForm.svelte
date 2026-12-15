<script lang="ts">
  import { Zap } from 'lucide-svelte';
  import { onMount } from 'svelte';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import type { TeamPersona } from '../../teamTypes';
  import { Banner, Button } from '../ui';
  import { errorMessage } from './teamPanelFormat';

  interface Props {
    persona: TeamPersona;
    /** Drafts are owned by the parent so they survive the form closing without firing. */
    event: string;
    source: string;
    payload: string;
    onClose: () => void;
  }

  let {
    persona,
    event = $bindable(),
    source = $bindable(),
    payload = $bindable(),
    onClose
  }: Props = $props();

  let error = $state<string | null>(null);
  let triggering = $state(false);
  let eventEl = $state<HTMLTextAreaElement | null>(null);

  onMount(() => {
    requestAnimationFrame(() => eventEl?.focus());
  });

  async function fireTrigger(e: SubmitEvent) {
    e.preventDefault();
    const target = persona;
    if (triggering) return;
    const trimmedEvent = event.trim();
    if (!trimmedEvent) {
      error = 'Describe the event to send.';
      return;
    }
    let parsedPayload: unknown = undefined;
    if (payload.trim()) {
      try {
        parsedPayload = JSON.parse(payload);
      } catch {
        error = 'Payload must be valid JSON.';
        return;
      }
    }
    error = null;
    triggering = true;
    try {
      const res = await teamStore.triggerPersona(target.id, {
        event: trimmedEvent,
        source: source.trim() || 'manual',
        payload: parsedPayload
      });
      const verb = { started: 'started', queued: 'queued', deduped: 'already queued' }[res.status];
      store.showToast(`Trigger ${verb} for ${target.name}`, { variant: 'success' });
      event = '';
      payload = '';
      onClose();
    } catch (err) {
      error = errorMessage(err, 'Trigger failed');
    } finally {
      triggering = false;
    }
  }
</script>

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
      onClose();
    }
  }}
>
  {#if error}
    <Banner tone="error" compact>{error}</Banner>
  {/if}
  <div class="trigger-field">
    <label for="team-trigger-event">Event</label>
    <textarea
      bind:this={eventEl}
      id="team-trigger-event"
      rows="2"
      bind:value={event}
      placeholder="e.g. New PR #42 opened by Sam: “Fix flaky login test”"
      maxlength="4000"
    ></textarea>
  </div>
  <div class="trigger-row">
    <div class="trigger-field">
      <label for="team-trigger-source">Source</label>
      <input id="team-trigger-source" type="text" bind:value={source} maxlength="64" />
    </div>
    <div class="trigger-field">
      <label for="team-trigger-payload">Payload <span class="optional">JSON, optional</span></label>
      <input
        id="team-trigger-payload"
        class="mono"
        type="text"
        bind:value={payload}
        placeholder={'{"pr": 42}'}
        spellcheck="false"
      />
    </div>
  </div>
  <div class="trigger-actions">
    <Button variant="ghost" size="sm" onclick={onClose}>Cancel</Button>
    <Button type="submit" variant="primary" size="sm" loading={triggering} disabled={!event.trim()}>
      {#if !triggering}<Zap size={11} aria-hidden="true" />{/if}
      <span>{triggering ? 'Sending…' : 'Fire trigger'}</span>
    </Button>
  </div>
</form>

<style>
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

  .trigger-field input.mono {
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
</style>
