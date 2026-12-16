<script lang="ts">
  import { Cloud, Laptop, MessageSquare, Play, RotateCcw, Sparkles, SlidersHorizontal, UserPlus } from 'lucide-svelte';
  import { store } from '../../stores/app.svelte';
  import { grokBotStore } from '../../stores/grokBot.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import { Button, ConfirmBar, IconButton } from '../ui';
  import GrokBotAskPopover from './GrokBotAskPopover.svelte';
  import { errorMessage } from './teamPanelFormat';

  interface Props {
    onManagePersonas: () => void;
  }

  let { onManagePersonas }: Props = $props();

  const RUN_CHECK_LABEL = 'Run check for all active bots';

  let confirmingReset = $state(false);
  let resetting = $state(false);
  let askOpen = $state(false);
  let askButtonEl = $state<HTMLButtonElement | null>(null);

  const pendingTotal = $derived(teamStore.pendingCount);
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

  function openBrainSettings() {
    store.settingsTab = 'brain';
    store.settingsOpen = true;
  }

  async function handleRunCheck() {
    if (teamStore.isAnyRunning) return;
    try {
      await teamStore.runAllPersonas();
    } catch (err) {
      store.showToast(errorMessage(err, 'Bot check failed'), { variant: 'error' });
    }
  }

  function closeAsk(restoreFocus?: boolean) {
    askOpen = false;
    if (restoreFocus) askButtonEl?.focus();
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
      store.showToast(errorMessage(err, 'Failed to reset bots feed'), { variant: 'error' });
    } finally {
      resetting = false;
    }
  }
</script>

<div class="team-header">
  <header class="ph-bar" aria-labelledby="team-all-heading">
    <span class="team-avatar" aria-hidden="true">
      <MessageSquare size={13} />
    </span>
    <h1 id="team-all-heading" class="ph-name" tabindex="-1">All Bots</h1>
    <span class="ph-sub">
      {teamStore.personas.length}
      {teamStore.personas.length === 1 ? 'bot' : 'bots'}
      {#if pendingTotal > 0}· {pendingTotal} pending{/if}
    </span>
    <div class="ph-actions">
      <button
        type="button"
        class="conn-pill"
        data-tone={connectionTone}
        onclick={openBrainSettings}
        aria-label={`Bot brain: ${connectionLabel}, ${connectionStatusText}. Open Cloud Brain settings`}
        title={isRemote && teamStore.brainConfig.remoteUrl
          ? `${teamStore.brainConfig.remoteUrl} · ${connectionStatusText}`
          : `Bots run on this Mac · ${connectionStatusText}`}
      >
        <span class="conn-dot" class:pulse={teamStore.connectionStatus === 'connecting'} aria-hidden="true"></span>
        {#if isRemote}
          <Cloud size={12} aria-hidden="true" />
        {:else}
          <Laptop size={12} aria-hidden="true" />
        {/if}
        <span class="btn-label">{connectionLabel}</span>
      </button>
      <Button
        size="sm"
        onclick={() => teamStore.openPersonaBuilder()}
        aria-label="New bot"
        title="Create a new bot in chat"
      >
        <UserPlus size={12} aria-hidden="true" />
        <span class="btn-label">New bot</span>
      </Button>
      {#if grokBotStore.bots.length > 0}
        <Button
          size="sm"
          bind:el={askButtonEl}
          active={askOpen}
          aria-haspopup="dialog"
          aria-expanded={askOpen}
          aria-controls={askOpen ? 'grok-ask-popover' : undefined}
          aria-label="Ask Grok Bot"
          title="Ask a headless Grok Bot routine"
          onclick={() => (askOpen = !askOpen)}
        >
          <Sparkles size={12} aria-hidden="true" />
          <span class="btn-label">Ask Grok Bot</span>
        </Button>
      {/if}
      <Button
        variant="primary"
        size="sm"
        loading={teamStore.isAnyRunning}
        onclick={() => void handleRunCheck()}
        disabled={teamStore.personas.length === 0}
        aria-label={teamStore.isAnyRunning ? 'Checking…' : RUN_CHECK_LABEL}
        title={RUN_CHECK_LABEL}
      >
        {#if teamStore.isAnyRunning}
          <span class="btn-label">Checking…</span>
        {:else}
          <Play size={11} aria-hidden="true" />
          <span class="btn-label">Run Check</span>
        {/if}
      </Button>
      <IconButton
        ariaLabel="Manage bots"
        title="Manage bots"
        aria-haspopup="dialog"
        onclick={onManagePersonas}
      >
        <SlidersHorizontal size={13} aria-hidden="true" />
      </IconButton>
      <IconButton
        id="team-overflow-reset"
        ariaLabel="Reset bots feed…"
        title="Reset bots feed…"
        active={confirmingReset}
        aria-expanded={confirmingReset}
        aria-controls="team-reset-confirm"
        onclick={() => (confirmingReset ? cancelReset() : (confirmingReset = true))}
      >
        <RotateCcw size={12} aria-hidden="true" />
      </IconButton>
    </div>
  </header>

  {#if confirmingReset}
    <div id="team-reset-confirm" class="ph-strip">
      <ConfirmBar
        message="Reset the bots feed?"
        description="This permanently deletes all bot messages and action cards. Your bots and their settings are kept. This can't be undone."
        confirmLabel={resetting ? 'Deleting…' : 'Delete all messages'}
        busy={resetting}
        onConfirm={() => void confirmReset()}
        onCancel={cancelReset}
      />
    </div>
  {/if}
</div>

<GrokBotAskPopover open={askOpen} anchorEl={askButtonEl} onClose={closeAsk} />

<style>
  .team-header {
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
  }

  .ph-bar {
    container: team-header / inline-size;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 8px;
    min-height: 44px;
    min-width: 0;
    padding: 0 18px;
    box-sizing: border-box;
  }

  .team-avatar {
    width: 22px;
    height: 22px;
    border-radius: 6px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .ph-name {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .ph-name:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
    border-radius: 3px;
  }

  .ph-sub {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .ph-actions {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    padding: 6px 0;
  }

  .ph-strip {
    max-width: 760px;
    margin: 0 auto;
    padding: 0 20px 10px;
  }

  /* Narrow panes: icon-only actions keep the bar a single 44px line (labels stay in aria-label). */
  @container team-header (max-width: 620px) {
    .btn-label {
      display: none;
    }
  }

  .conn-pill {
    --tone: var(--success);
    height: 26px;
    padding: 0 9px 0 8px;
    border-radius: 999px;
    border: none;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .conn-pill[data-tone='warn'] {
    --tone: var(--warning);
  }

  .conn-pill[data-tone='bad'] {
    --tone: var(--danger);
  }

  .conn-pill:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .conn-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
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

  @keyframes dot-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .conn-dot.pulse {
      animation: none;
    }
  }
</style>
