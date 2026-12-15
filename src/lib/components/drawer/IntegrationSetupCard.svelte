<script lang="ts">
  import type { Snippet } from 'svelte';
  import { KeyRound, Settings } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { Button } from '../ui';

  interface Props {
    ariaLabel: string;
    title: string;
    inputId: string;
    inputLabel: string;
    placeholder: string;
    submitLabel: string;
    /** Persists the trimmed secret; the card clears its input once this resolves. */
    onSave: (value: string) => Promise<void>;
    description: Snippet;
  }

  let { ariaLabel, title, inputId, inputLabel, placeholder, submitLabel, onSave, description }: Props =
    $props();

  let value = $state('');
  let saving = $state(false);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = value.trim();
    if (!trimmed) return;
    saving = true;
    try {
      await onSave(trimmed);
      value = '';
    } finally {
      saving = false;
    }
  }
</script>

<section class="setup-card" aria-label={ariaLabel}>
  <div class="setup-head">
    <KeyRound size={15} aria-hidden="true" />
    <h3>{title}</h3>
  </div>
  <p class="setup-desc">{@render description()}</p>
  <form class="setup-form" onsubmit={submit}>
    <label for={inputId} class="setup-label">{inputLabel}</label>
    <input
      id={inputId}
      type="password"
      class="setup-input"
      {placeholder}
      autocomplete="off"
      bind:value
    />
    <Button type="submit" variant="primary" loading={saving} disabled={!value.trim()}>
      {saving ? 'Saving…' : submitLabel}
    </Button>
  </form>
  <div>
    <Button size="sm" onclick={() => store.openSettings('integrations')}>
      <Settings size={12} aria-hidden="true" />
      <span>Open Settings</span>
    </Button>
  </div>
</section>

<style>
  .setup-card {
    padding: 12px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .setup-head {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--text-strong);
  }

  .setup-head h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .setup-desc {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .setup-desc :global(code) {
    font-family: var(--font-mono);
    font-size: 11px;
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .setup-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .setup-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .setup-input {
    width: 100%;
    height: 32px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-family: var(--font-mono);
    font-size: 12px;
    box-sizing: border-box;
  }

  .setup-input:focus {
    outline: none;
    border-color: var(--focus-ring);
    box-shadow: 0 0 0 1px var(--focus-ring);
  }
</style>
