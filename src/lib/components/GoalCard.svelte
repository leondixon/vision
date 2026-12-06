<script lang="ts">
  import { Target, Users, CheckCircle2, ArrowRight, Sparkles, ShieldAlert } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { ThreadWorkflow } from '../types';

  interface Props {
    workflow: ThreadWorkflow;
    timestamp?: string;
    openDecisionCount?: number;
    assigning?: boolean;
    streaming?: boolean;
    onApplyTeam?: () => Promise<unknown> | void;
    onStartGrill?: () => void;
  }

  let {
    workflow,
    timestamp = '',
    openDecisionCount = 0,
    assigning = false,
    streaming = false,
    onApplyTeam,
    onStartGrill
  }: Props = $props();

  const difficultyLabel = $derived(
    workflow.difficulty === 'complex'
      ? 'Complex'
      : workflow.difficulty === 'simple'
        ? 'Simple'
        : 'Moderate'
  );
  const riskLabel = $derived(
    workflow.risk === 'high' ? 'High Risk' : workflow.risk === 'low' ? 'Low Risk' : 'Medium Risk'
  );
  const recommendedBots = $derived(
    workflow.recommended_bot_ids
      .map((id) => store.bots.find((b) => b.id === id))
      .filter((b): b is NonNullable<typeof b> => Boolean(b))
  );
</script>

<div class="goal-card">
  <div class="goal-head">
    <div class="goal-head-left">
      <span class="goal-badge">
        <Target size={12} />
        <span>Goal Identified</span>
      </span>
      <span class="tier-pill is-{workflow.difficulty}">{difficultyLabel}</span>
      <span class="tier-pill is-risk-{workflow.risk}">
        {#if workflow.risk === 'high'}
          <ShieldAlert size={11} />
        {/if}
        <span>{riskLabel}</span>
      </span>
    </div>
    {#if timestamp}
      <span class="goal-time">{timestamp}</span>
    {/if}
  </div>

  <div class="goal-title">{workflow.goal}</div>

  {#if workflow.context_summary}
    <p class="goal-summary">{workflow.context_summary}</p>
  {/if}

  {#if workflow.rationale}
    <p class="goal-rationale">{workflow.rationale}</p>
  {/if}

  {#if workflow.recommended_team_name || workflow.recommended_bot_names.length > 0}
    <div class="team-rec-row">
      <div class="team-rec-left">
        <span class="team-rec-label">
          <Users size={12} />
          <span>Recommended:</span>
        </span>
        {#if workflow.recommended_team_name}
          <span class="team-name-pill">{workflow.recommended_team_name}</span>
        {/if}
        {#if recommendedBots.length > 0}
          <div class="rec-bots">
            {#each recommendedBots as bot (bot.id)}
              <span class="rec-bot-chip">
                <BotAvatar shape={bot.shape} color={bot.color} size={15} />
                <span>{bot.name}</span>
              </span>
            {/each}
          </div>
        {:else}
          {#each workflow.recommended_bot_names as name (name)}
            <span class="rec-bot-chip">{name}</span>
          {/each}
        {/if}
      </div>

      {#if workflow.team_applied}
        <span class="assigned-pill">
          <CheckCircle2 size={12} />
          <span>Assigned</span>
        </span>
      {:else if onApplyTeam}
        <button
          type="button"
          class="assign-btn"
          disabled={assigning}
          onclick={() => onApplyTeam?.()}
        >
          <span>{assigning ? 'Assigning…' : 'Assign Team'}</span>
        </button>
      {/if}
    </div>
  {/if}

  <div class="goal-footer">
    {#if workflow.stage === 'done'}
      <div class="auto-impl-bar">
        <CheckCircle2 size={12} />
        <span>Completed</span>
      </div>
    {:else if workflow.stage === 'grilling'}
      <button
        type="button"
        class="grill-bar"
        onclick={() => onStartGrill?.()}
        disabled={!onStartGrill || (openDecisionCount === 0 && streaming)}
      >
        <span class="gb-left">
          <Sparkles size={12} />
          <span>
            {openDecisionCount > 0
              ? `Grill required · ${openDecisionCount} open ${openDecisionCount === 1 ? 'question' : 'questions'}`
              : streaming
                ? 'Drafting spec…'
                : 'All grill decisions settled — ready for Spec'}
          </span>
        </span>
        {#if onStartGrill}
          <span class="gb-action">
            <span>{openDecisionCount > 0 ? 'Open Decisions' : streaming ? 'Working…' : 'Draft Spec'}</span>
            <ArrowRight size={12} />
          </span>
        {/if}
      </button>
    {:else if workflow.stage === 'spec_review'}
      <div class="spec-review-bar">
        <Sparkles size={12} />
        <span>Spec ready for review</span>
      </div>
    {:else if workflow.stage === 'implementing' && openDecisionCount > 0}
      <button
        type="button"
        class="grill-bar"
        onclick={() => onStartGrill?.()}
        disabled={!onStartGrill}
      >
        <span class="gb-left">
          <Sparkles size={12} />
          <span>
            Paused · {openDecisionCount} open {openDecisionCount === 1 ? 'decision' : 'decisions'}
          </span>
        </span>
        {#if onStartGrill}
          <span class="gb-action">
            <span>Open Decisions</span>
            <ArrowRight size={12} />
          </span>
        {/if}
      </button>
    {:else}
      <div class="auto-impl-bar">
        <CheckCircle2 size={12} />
        <span>In progress · Tech Lead guiding execution</span>
      </div>
    {/if}
  </div>
</div>

<style>
  .goal-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 15px 18px;
    border-radius: 18px;
    background: linear-gradient(180deg, var(--accent-soft), var(--bg-surface) 38%);
    border: 1px solid var(--accent-border);
    color: var(--text-primary);
  }

  .goal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .goal-head-left {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .goal-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-color);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
  }

  .tier-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .tier-pill.is-simple,
  .tier-pill.is-risk-low {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.12);
    border-color: rgba(34, 197, 94, 0.28);
  }

  .tier-pill.is-moderate,
  .tier-pill.is-risk-medium {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.12);
    border-color: rgba(245, 158, 11, 0.28);
  }

  .tier-pill.is-complex,
  .tier-pill.is-risk-high {
    color: #ef4444;
    background: rgba(239, 68, 68, 0.12);
    border-color: rgba(239, 68, 68, 0.28);
  }

  .goal-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .goal-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .goal-summary {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.46;
    color: var(--text-secondary);
  }

  .goal-rationale {
    margin: 0;
    font-size: 12px;
    line-height: 1.42;
    color: var(--text-muted);
  }

  .team-rec-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 9px 12px;
    border-radius: 14px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .team-rec-left {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .team-rec-label {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .team-name-pill {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
  }

  .rec-bots {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }

  .rec-bot-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 500;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .assigned-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: #22c55e;
  }

  .assign-btn {
    padding: 5px 12px;
    border-radius: 999px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: filter 0.14s ease, border-color 0.14s ease;
  }

  .assign-btn:hover:not(:disabled) {
    filter: brightness(1.08);
    border-color: var(--accent-color);
  }

  .goal-footer {
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .grill-bar {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: #f59e0b;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    text-align: left;
  }

  .grill-bar:disabled {
    cursor: default;
  }

  .gb-left,
  .gb-action {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .auto-impl-bar {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 500;
    color: #22c55e;
  }

  .spec-review-bar {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 600;
    color: #f59e0b;
  }
</style>
