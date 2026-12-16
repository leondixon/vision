<script lang="ts">
  import { Cloud, Laptop, Plug } from 'lucide-svelte';
  import { teamStore } from '../../stores/team.svelte';
  import Banner from '../ui/Banner.svelte';
  import Button from '../ui/Button.svelte';
  import FieldGrid from './FieldGrid.svelte';
  import { LOCAL_MACHINE, type SectionId, type StatusTone } from './model';
  import type { SettingsSearch } from './search.svelte';
  import SecretInput from './SecretInput.svelte';
  import SettingsCard from './SettingsCard.svelte';
  import SettingsSection from './SettingsSection.svelte';
  import SettingText from './SettingText.svelte';
  import type { BrainState } from './state.svelte';
  import StatusBadge from './StatusBadge.svelte';
  import TextInput from './TextInput.svelte';

  interface Props {
    search: SettingsSearch;
    onOpen: (id: SectionId) => void;
    brain: BrainState;
  }

  let { search, onOpen, brain }: Props = $props();

  const STATUS_LABELS = {
    connected: 'Connected',
    connecting: 'Connecting…',
    disconnected: 'Disconnected',
    error: 'Connection error'
  } as const;

  const STATUS_TONES: Record<keyof typeof STATUS_LABELS, StatusTone> = {
    connected: 'ok',
    connecting: 'warn',
    disconnected: 'neutral',
    error: 'error'
  };

  const entry = $derived(search.entry('cloud-brain'));
</script>

<SettingsSection id="brain" {search} {onOpen}>
  {#snippet actions()}
    <span role="status" aria-live="polite">
      <StatusBadge
        tone={STATUS_TONES[teamStore.connectionStatus]}
        label={`${teamStore.brainConfig.mode === 'remote' ? 'Cloud VM' : 'Local'} · ${STATUS_LABELS[teamStore.connectionStatus]}`}
      />
    </span>
  {/snippet}

  {#if search.show('cloud-brain')}
    {#if teamStore.connectionStatus === 'error' && teamStore.connectionError}
      <Banner tone="error" compact>{teamStore.connectionError}</Banner>
    {/if}

    <SettingsCard
      as="form"
      aria-labelledby="brain-card-title"
      onsubmit={(e: SubmitEvent) => {
        e.preventDefault();
        void brain.save();
      }}
    >
      {#snippet icon()}<Cloud size={14} aria-hidden="true" />{/snippet}
      {#snippet heading()}
        <SettingText labelId="brain-card-title" label={entry.label} description={entry.description} {search} />
      {/snippet}

      <fieldset class="brain-modes">
        <legend class="sr-only">Bot brain location</legend>
        <label class="brain-mode" class:selected={brain.mode === 'local'}>
          <input
            type="radio"
            name="brain-mode"
            value="local"
            bind:group={brain.mode}
            onchange={() => brain.resetFeedback()}
          />
          <span class="brain-mode-icon" aria-hidden="true"><Laptop size={15} /></span>
          <span class="brain-mode-text">
            <strong>Local backend</strong>
            <span>Runs bots {LOCAL_MACHINE}. Default — no setup required.</span>
          </span>
        </label>
        <label class="brain-mode" class:selected={brain.mode === 'remote'}>
          <input
            type="radio"
            name="brain-mode"
            value="remote"
            bind:group={brain.mode}
            onchange={() => brain.resetFeedback()}
          />
          <span class="brain-mode-icon" aria-hidden="true"><Cloud size={15} /></span>
          <span class="brain-mode-text">
            <strong>Remote cloud VM</strong>
            <span>Bots connect to your always-on VM over Tailscale/HTTPS; coding chats stay local.</span>
          </span>
        </label>
      </fieldset>

      {#if brain.mode === 'remote'}
        <FieldGrid>
          <label for="brain-url">VM backend URL</label>
          <TextInput
            id="brain-url"
            type="url"
            inputmode="url"
            fluid
            placeholder="http://my-vm.tailnet:47821"
            autocomplete="off"
            spellcheck="false"
            required
            aria-invalid={brain.error ? 'true' : undefined}
            aria-describedby={brain.error ? 'brain-error' : undefined}
            bind:value={brain.url}
            oninput={() => brain.resetFeedback()}
          />

          <label for="brain-token">Auth token</label>
          <SecretInput
            id="brain-token"
            name="auth token"
            placeholder="Optional bearer token"
            fluid
            bind:value={brain.token}
            oninput={() => brain.resetFeedback()}
          />
        </FieldGrid>
      {/if}

      {#if brain.error}
        <div id="brain-error">
          <Banner tone="error" compact>{brain.error}</Banner>
        </div>
      {/if}

      {#snippet footer()}
        <div class="brain-test-result" role="status" aria-live="polite">
          {#if brain.testing}
            <span class="hint">Testing connection…</span>
          {:else if brain.testResult}
            <StatusBadge
              tone={brain.testResult.ok ? 'ok' : 'error'}
              label={brain.testResult.ok ? `Reachable · ${Math.round(brain.testResult.latencyMs)} ms` : 'Unreachable'}
            />
            {#if brain.testResult.message}
              <span class="hint">{brain.testResult.message}</span>
            {/if}
          {/if}
        </div>

        {#if brain.mode === 'remote'}
          <Button
            variant="secondary"
            loading={brain.testing}
            disabled={brain.saving}
            onclick={() => void brain.test()}
          >
            {#if !brain.testing}<Plug size={13} aria-hidden="true" />{/if}
            <span>{brain.testing ? 'Testing…' : 'Test connection'}</span>
          </Button>
        {/if}
        <Button
          type="submit"
          variant="primary"
          loading={brain.saving}
          disabled={brain.testing || (!brain.dirty && teamStore.connectionStatus === 'connected')}
        >
          <span>{brain.saving ? 'Saving…' : brain.mode === 'remote' ? 'Save & connect' : 'Use local backend'}</span>
        </Button>
      {/snippet}
    </SettingsCard>

    <p class="brain-note">
      New to the bots VM? See <code>docs/team-vm-setup.md</code> to run the Roger backend on an always-on VM
      and reach it privately over Tailscale (or HTTPS behind an auth token).
    </p>
  {/if}
</SettingsSection>

<style>
  .brain-modes {
    margin: 0;
    padding: 0;
    border: none;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .brain-mode {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 10px 11px;
    border-radius: 9px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    cursor: pointer;
    transition:
      background-color 120ms ease,
      border-color 120ms ease;
  }

  .brain-mode:hover {
    background: color-mix(in srgb, var(--text-primary) 4%, var(--bg-elevated));
    border-color: var(--border-medium);
  }

  .brain-mode.selected {
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }

  .brain-mode input {
    position: absolute;
    opacity: 0;
    width: 1px;
    height: 1px;
    margin: 0;
  }

  .brain-mode:has(input:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .brain-mode-icon {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    border-radius: 7px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-surface-active);
    color: var(--text-secondary);
  }

  .brain-mode.selected .brain-mode-icon {
    background: var(--accent-color);
    color: var(--text-on-accent);
  }

  .brain-mode-text {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .brain-mode-text strong {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .brain-mode-text span {
    font-size: 11.5px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .brain-test-result {
    margin-right: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .hint {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .brain-note {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-secondary);
  }

  .brain-note code {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  @media (max-width: 640px) {
    .brain-modes {
      grid-template-columns: 1fr;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .brain-mode {
      transition: none;
    }
  }
</style>
