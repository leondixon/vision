<script lang="ts">
  import { Bell, Bot, Check, Clock, Cloud, Copy, Cpu, FolderOpen, Pause, Pencil, Play, Sparkles, Square, Zap } from 'lucide-svelte';
  import { onDestroy } from 'svelte';
  import { store } from '../../stores/app.svelte';
  import { teamStore } from '../../stores/team.svelte';
  import {
    EVENT_SUBSCRIPTION_LABELS,
    PERSONA_HEALTH_LABELS,
    personaHealth,
    personaRuntimeDescription,
    personaRuntimeLabel,
    personaScheduleLine,
    shortenHomePath
  } from '../../teamDisplay';
  import type { TeamPersona } from '../../teamTypes';
  import RobotAvatar from '../RobotAvatar.svelte';
  import { Button } from '../ui';
  import { absoluteTime, errorMessage } from './teamPanelFormat';

  interface Props {
    persona: TeamPersona;
    nowMs: number;
    triggerOpen: boolean;
    onToggleTrigger: () => void;
    onEdit: () => void;
  }

  let { persona, nowMs, triggerOpen, onToggleTrigger, onEdit }: Props = $props();

  let stopping = $state(false);
  let togglingEnabled = $state(false);
  let pathCopied = $state(false);
  let pathCopiedTimer: ReturnType<typeof setTimeout> | null = null;

  const running = $derived(teamStore.isPersonaRunning(persona.id));
  const health = $derived(personaHealth(persona, running));
  const agentName = $derived(personaRuntimeLabel(persona, store.agents));
  const autoRouted = $derived(persona.routingMode === 'auto' && persona.runtime !== 'cursor');
  const scheduleLine = $derived(personaScheduleLine(persona, nowMs));
  const runCheckLabel = $derived(`Run check for ${persona.name}`);
  const eventLabels = $derived(persona.eventSubscriptions.map((ev) => EVENT_SUBSCRIPTION_LABELS[ev]));

  $effect(() => {
    void persona.id;
    pathCopied = false;
  });

  onDestroy(() => {
    if (pathCopiedTimer) clearTimeout(pathCopiedTimer);
  });

  async function handleRunCheck() {
    if (running) return;
    try {
      await teamStore.runPersona(persona.id);
    } catch (err) {
      store.showToast(errorMessage(err, 'Bot check failed'), { variant: 'error' });
    }
  }

  async function handleStop() {
    const target = persona;
    if (stopping) return;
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

  async function toggleEnabled() {
    const target = persona;
    if (togglingEnabled) return;
    togglingEnabled = true;
    const next = !target.enabled;
    try {
      await teamStore.updatePersona(target.id, { enabled: next });
      store.showToast(next ? `Resumed ${target.name}` : `Paused ${target.name}`);
    } catch (err) {
      store.showToast(errorMessage(err, `Failed to update ${target.name}`), { variant: 'error' });
    } finally {
      togglingEnabled = false;
    }
  }

  async function copyWorkspacePath(path: string) {
    try {
      if (window.clankers?.copyText) await window.clankers.copyText(path);
      else await navigator.clipboard.writeText(path);
      pathCopied = true;
      store.showToast('Workspace path copied', { variant: 'success' });
      if (pathCopiedTimer) clearTimeout(pathCopiedTimer);
      pathCopiedTimer = setTimeout(() => {
        pathCopiedTimer = null;
        pathCopied = false;
      }, 1600);
    } catch (err) {
      store.showToast(errorMessage(err, 'Could not copy the workspace path'), { variant: 'error' });
    }
  }
</script>

<div class="team-header">
  <header class="ph-bar" aria-labelledby="team-persona-heading">
    <span class="ph-avatar" aria-hidden="true">
      <RobotAvatar
        avatar={persona.avatar}
        personaId={persona.id}
        name={persona.name}
        initials={persona.initials}
        accent={persona.accent}
        size={22}
        rounded="rounded"
      />
      <span class="ph-status" data-health={health}></span>
    </span>
    <h1 id="team-persona-heading" class="ph-name" title={persona.name}>{persona.name}</h1>
    <span class="ph-role" title={persona.role}>{persona.role}</span>
    <span class="ph-health" data-health={health}>
      {health === 'off' ? 'Paused' : PERSONA_HEALTH_LABELS[health]}
    </span>

    <div class="ph-actions">
      <Button
        id="team-trigger-toggle"
        size="sm"
        aria-expanded={triggerOpen}
        aria-controls="team-trigger-form"
        aria-label={`Trigger ${persona.name}`}
        disabled={!persona.enabled}
        title={persona.enabled ? `Send a test event to ${persona.name}` : `${persona.name} is paused`}
        onclick={onToggleTrigger}
      >
        <Zap size={12} aria-hidden="true" />
        <span class="btn-label">Trigger</span>
      </Button>
      {#if running}
        <Button
          variant="danger"
          size="sm"
          loading={stopping}
          onclick={() => void handleStop()}
          aria-label={`Stop ${persona.name}'s current turn`}
        >
          {#if !stopping}<Square size={10} aria-hidden="true" />{/if}
          <span class="btn-label">{stopping ? 'Stopping…' : 'Stop'}</span>
        </Button>
      {:else}
        <Button
          variant="primary"
          size="sm"
          onclick={() => void handleRunCheck()}
          disabled={!persona.enabled}
          aria-label={runCheckLabel}
          title={runCheckLabel}
        >
          <Play size={11} aria-hidden="true" />
          <span class="btn-label">Run</span>
        </Button>
      {/if}
      <Button
        size="sm"
        loading={togglingEnabled}
        aria-pressed={!persona.enabled}
        aria-label={persona.enabled ? `Pause ${persona.name}` : `Resume ${persona.name}`}
        title={persona.enabled
          ? 'Pause: skip scheduled runs and Run Check'
          : 'Resume scheduled runs and Run Check'}
        onclick={() => void toggleEnabled()}
      >
        {#if persona.enabled}
          <Pause size={11} aria-hidden="true" />
          <span class="btn-label">Pause</span>
        {:else}
          <Play size={11} aria-hidden="true" />
          <span class="btn-label">Resume</span>
        {/if}
      </Button>
      <Button size="sm" aria-haspopup="dialog" onclick={onEdit} aria-label={`Edit ${persona.name}`}>
        <Pencil size={12} aria-hidden="true" />
        <span class="btn-label">Edit</span>
      </Button>
    </div>
  </header>

  <div class="ph-chips">
    <span
      class="meta-chip"
      data-runtime={persona.runtime}
      title={personaRuntimeDescription(persona, store.agents)}
    >
      {#if persona.runtime === 'llm'}
        <Cloud size={11} aria-hidden="true" />
      {:else}
        <Bot size={11} aria-hidden="true" />
      {/if}
      <span class="sr-only">Runtime:</span>
      {agentName}
    </span>
    {#if autoRouted}
      <span
        class="meta-chip route-chip"
        title="Smart routing: each message is routed to the best agent and model (fast for chat, Opus for deep reasoning, Neon/Sonnet for tools and delegation). The agent and model shown here are the fallback."
      >
        <Sparkles size={11} aria-hidden="true" />
        Auto-route
      </span>
    {/if}
    <span
      class="meta-item schedule-item"
      title={[
        persona.cronExpr ? `Cron: ${persona.cronExpr} (UTC)` : null,
        persona.lastRunAt ? `Last run ${absoluteTime(persona.lastRunAt)}` : 'Never run'
      ]
        .filter(Boolean)
        .join(' · ')}
    >
      <Clock size={11} aria-hidden="true" />
      <span class="sr-only">Schedule:</span>
      {scheduleLine}
    </span>
    {#if eventLabels.length > 0}
      <span class="meta-item events-item" title={`Wakes on: ${eventLabels.join(', ')}`}>
        <Bell size={11} aria-hidden="true" />
        <span class="sr-only">Wakes on events:</span>
        {eventLabels.length === 1 ? eventLabels[0] : `${eventLabels.length} events`}
      </span>
    {/if}
    {#if persona.model}
      <span class="meta-item mono" title={autoRouted ? 'Fallback model' : 'Model'}>
        <Cpu size={11} aria-hidden="true" />
        <span class="sr-only">{autoRouted ? 'Fallback model:' : 'Model:'}</span>
        {persona.model}
      </span>
    {/if}
    {#if persona.workspaceDir}
      <button
        type="button"
        class="meta-item path-chip"
        onclick={() => void copyWorkspacePath(persona.workspaceDir)}
        title={`${persona.workspaceDir} — click to copy`}
        aria-label={`Copy workspace path ${persona.workspaceDir}`}
      >
        <FolderOpen size={11} aria-hidden="true" />
        <span class="path-text">{shortenHomePath(persona.workspaceDir)}</span>
        {#if pathCopied}
          <Check size={11} aria-hidden="true" />
        {:else}
          <Copy size={11} aria-hidden="true" class="path-copy-icon" />
        {/if}
      </button>
    {/if}
  </div>
</div>

<style>
  .team-header {
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
  }

  .ph-bar {
    container: team-header / inline-size;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    min-width: 0;
    padding: 0 18px;
    box-sizing: border-box;
  }

  .ph-avatar {
    position: relative;
    width: 22px;
    height: 22px;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .ph-status {
    --health: var(--success);
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--health);
    border: 1.5px solid var(--bg-chat);
    box-sizing: border-box;
  }

  [data-health='idle'] {
    --health: var(--warning);
  }

  [data-health='off'] {
    --health: var(--text-muted);
  }

  [data-health='error'] {
    --health: var(--danger);
  }

  [data-health='running'] {
    --health: var(--accent-color);
  }

  .ph-status[data-health='running'] {
    animation: dot-pulse 1.2s ease-in-out infinite;
  }

  .ph-name {
    margin: 0;
    min-width: 0;
    flex-shrink: 1;
    font-size: 13.5px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ph-role {
    min-width: 0;
    flex-shrink: 2;
    font-size: 11.5px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ph-health {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .ph-health::before {
    content: '';
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--health, var(--success));
  }

  .ph-health[data-health='error'] {
    color: var(--danger);
  }

  .ph-actions {
    margin-left: auto;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .ph-chips {
    display: flex;
    align-items: center;
    gap: 4px 10px;
    flex-wrap: wrap;
    min-width: 0;
    margin-top: -6px;
    padding: 0 18px 7px 48px;
  }

  /* Narrow panes: icon-only actions keep the bar a single 44px line (labels stay in aria-label). */
  @container team-header (max-width: 560px) {
    .btn-label,
    .ph-health {
      display: none;
    }
  }

  .meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    height: 19px;
    padding: 0 6px;
    border-radius: 5px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    box-sizing: border-box;
  }

  .meta-chip[data-runtime='acp'] {
    color: var(--accent-text);
    background: var(--accent-soft);
  }

  .meta-chip[data-runtime='cursor'] {
    color: var(--warning);
    background: var(--warning-soft);
  }

  .route-chip {
    color: var(--accent-text);
    background: var(--accent-soft);
    cursor: help;
  }

  .meta-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .meta-item.mono {
    font-family: var(--font-mono);
    font-size: 10.5px;
  }

  .schedule-item {
    font-variant-numeric: tabular-nums;
  }

  .events-item {
    color: var(--accent-text);
  }

  .path-chip {
    cursor: pointer;
    height: 19px;
    padding: 0 5px;
    margin-left: -5px;
    border: none;
    border-radius: 5px;
    background: transparent;
    font-family: var(--font-mono);
    font-size: 10.5px;
    max-width: 340px;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .path-chip:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .path-chip:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .path-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .path-chip :global(.path-copy-icon) {
    flex-shrink: 0;
    opacity: 0;
    transition: opacity 120ms ease;
  }

  .path-chip:hover :global(.path-copy-icon),
  .path-chip:focus-visible :global(.path-copy-icon) {
    opacity: 1;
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
    .ph-status[data-health='running'] {
      animation: none;
    }
  }
</style>
