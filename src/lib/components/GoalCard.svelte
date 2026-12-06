<script lang="ts">
  import {
    Target,
    CheckCircle2,
    ArrowRight,
    Sparkles,
    ChevronDown,
    ChevronUp,
    SlidersHorizontal
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import { store } from '../stores/app.svelte';
  import type { ThreadWorkflow } from '../types';

  interface Props {
    workflow: ThreadWorkflow;
    timestamp?: string;
    openDecisionCount?: number;
    assigning?: boolean;
    streaming?: boolean;
    expanded?: boolean;
    recentlyAbsorbed?: boolean;
    onToggleExpand?: () => void;
    onApplyTeam?: () => Promise<unknown> | void;
    onStartGrill?: () => void;
    onRefineGoal?: (section: string, proposedChange: string) => Promise<unknown> | void;
  }

  let {
    workflow,
    timestamp = '',
    openDecisionCount = 0,
    assigning = false,
    streaming = false,
    expanded = undefined,
    recentlyAbsorbed = false,
    onToggleExpand,
    onApplyTeam,
    onStartGrill,
    onRefineGoal
  }: Props = $props();

  let localExpanded = $state(true);
  let refiningOpen = $state(false);
  let refineSection = $state('');
  let refineDelta = $state('');
  let refiningBusy = $state(false);

  const isExpanded = $derived(expanded ?? localExpanded);

  function toggleExpand() {
    if (onToggleExpand) {
      onToggleExpand();
    } else {
      localExpanded = !localExpanded;
    }
  }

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

  const recommendedTeam = $derived.by(() => {
    const teamId = workflow.recommended_team_id?.trim();
    if (teamId) {
      const byId = store.teams.find((t) => t.id === teamId);
      if (byId) return byId;
    }
    const teamName = workflow.recommended_team_name?.trim().toLowerCase();
    if (teamName) {
      return store.teams.find((t) => t.name.trim().toLowerCase() === teamName) ?? null;
    }
    return null;
  });
  const recommendedTeamName = $derived(
    workflow.recommended_team_name?.trim() || recommendedTeam?.name || ''
  );
  const hasRecommendedTeam = $derived(Boolean(recommendedTeamName));
  const teamMemberIds = $derived(new Set((recommendedTeam?.members ?? []).map((m) => m.bot_id)));
  const teamMemberNames = $derived(
    new Set((recommendedTeam?.members ?? []).map((m) => m.name.trim().toLowerCase()))
  );
  const resolvedRecommendedBots = $derived(
    workflow.recommended_bot_ids
      .map((id) => store.bots.find((b) => b.id === id))
      .filter((b): b is NonNullable<typeof b> => Boolean(b))
  );
  const displayedBots = $derived.by(() => {
    if (resolvedRecommendedBots.length === 0) return [];
    if (!hasRecommendedTeam) return resolvedRecommendedBots;
    return recommendedTeam
      ? resolvedRecommendedBots.filter((b) => !teamMemberIds.has(b.id))
      : [];
  });
  const displayedFallbackBotNames = $derived.by(() => {
    if (resolvedRecommendedBots.length > 0) return [];
    if (!hasRecommendedTeam) return workflow.recommended_bot_names;
    return recommendedTeam
      ? workflow.recommended_bot_names.filter(
          (name) => !teamMemberNames.has(name.trim().toLowerCase())
        )
      : [];
  });

  const hasTeamRecommendation = $derived(
    hasRecommendedTeam || displayedBots.length > 0 || displayedFallbackBotNames.length > 0
  );
  const goalVersion = $derived(workflow.goal_version ?? 1);
  const hasRefinement = $derived(goalVersion > 1 || Boolean(workflow.last_refined_note));

  async function submitRefineGoal(e?: SubmitEvent) {
    e?.preventDefault();
    if (!onRefineGoal || refiningBusy) return;
    const sec = refineSection.trim() || 'Direction';
    const delta = refineDelta.trim();
    if (!delta) return;
    refiningBusy = true;
    try {
      await onRefineGoal(sec, delta);
      refineSection = '';
      refineDelta = '';
      refiningOpen = false;
    } finally {
      refiningBusy = false;
    }
  }
</script>

<div class="goal-card" class:is-collapsed={!isExpanded} class:is-absorbing={recentlyAbsorbed}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="goal-head" onclick={toggleExpand}>
    <div class="goal-head-left">
      <span class="goal-badge">
        <Target size={11.5} />
        <span>Goal</span>
      </span>

      {#if hasRecommendedTeam}
        <span
          class="team-name-pill"
          title={recommendedTeam && recommendedTeam.members.length > 0
            ? recommendedTeam.members.map((m) => m.name).join(', ')
            : undefined}>{recommendedTeamName}</span
        >
      {/if}

      {#if displayedBots.length > 0}
        {#each displayedBots as bot (bot.id)}
          <span class="rec-bot-chip">
            <BotAvatar shape={bot.shape} color={bot.color} size={14} />
            <span>{bot.name}</span>
          </span>
        {/each}
      {:else if displayedFallbackBotNames.length > 0}
        {#each displayedFallbackBotNames as name (name)}
          <span class="rec-bot-chip">{name}</span>
        {/each}
      {/if}

      <span class="goal-meta-text">{difficultyLabel} · {riskLabel}</span>

      {#if hasRefinement}
        <span class="updated-pill">Updated{goalVersion > 1 ? ` · v${goalVersion}` : ''}</span>
      {/if}
    </div>

    <div class="goal-head-right">
      {#if hasTeamRecommendation && !workflow.team_applied && onApplyTeam}
        <button
          type="button"
          class="assign-btn"
          disabled={assigning}
          onclick={(e) => {
            e.stopPropagation();
            onApplyTeam?.();
          }}
        >
          <span>{assigning ? 'Assigning…' : 'Assign Team'}</span>
        </button>
      {/if}

      {#if timestamp}
        <span class="goal-time">{timestamp}</span>
      {/if}

      <button
        type="button"
        class="expand-btn"
        aria-expanded={isExpanded}
        onclick={(e) => {
          e.stopPropagation();
          toggleExpand();
        }}
      >
        <span>{isExpanded ? 'Collapse' : 'Expand'}</span>
        {#if isExpanded}
          <ChevronUp size={12} />
        {:else}
          <ChevronDown size={12} />
        {/if}
      </button>
    </div>
  </div>

  <div class="goal-title">{workflow.goal}</div>

  {#if isExpanded}
    {#if workflow.context_summary}
      <p class="goal-summary">{workflow.context_summary}</p>
    {/if}

    {#if workflow.rationale}
      <p class="goal-rationale">{workflow.rationale}</p>
    {/if}

    {#if workflow.last_refined_note}
      <div class="refined-highlight" class:is-fresh={recentlyAbsorbed}>
        <span class="refined-tag">
          Refined{workflow.last_refined_section ? ` · ${workflow.last_refined_section}` : ''}
        </span>
        <span class="refined-note">{workflow.last_refined_note}</span>
      </div>
    {/if}

    {#if refiningOpen && onRefineGoal}
      <form class="refine-form" onsubmit={submitRefineGoal}>
        <input
          type="text"
          class="refine-input is-sec selectable"
          placeholder="Section (e.g. Scope)"
          bind:value={refineSection}
          disabled={refiningBusy}
        />
        <input
          type="text"
          class="refine-input is-delta selectable"
          placeholder="Proposed change to goal…"
          bind:value={refineDelta}
          disabled={refiningBusy}
        />
        <button
          type="submit"
          class="refine-submit-btn"
          disabled={refiningBusy || !refineDelta.trim()}
        >
          {refiningBusy ? 'Adding…' : 'Propose'}
        </button>
        <button
          type="button"
          class="refine-cancel-btn"
          disabled={refiningBusy}
          onclick={() => (refiningOpen = false)}
        >
          Cancel
        </button>
      </form>
    {/if}

    <div class="goal-footer">
      <div class="goal-footer-left">
        {#if workflow.stage === 'done'}
          <span class="status-inline is-done">
            <CheckCircle2 size={12} />
            <span>Completed</span>
          </span>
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
                  ? `${openDecisionCount} open ${openDecisionCount === 1 ? 'decision' : 'decisions'}`
                  : streaming
                    ? 'Drafting spec…'
                    : 'Decisions settled — ready for Spec'}
              </span>
            </span>
            {#if onStartGrill}
              <span class="gb-action">
                <span
                  >{openDecisionCount > 0
                    ? 'Open Decisions'
                    : streaming
                      ? 'Working…'
                      : 'Draft Spec'}</span
                >
                <ArrowRight size={12} />
              </span>
            {/if}
          </button>
        {:else if workflow.stage === 'spec_review'}
          <span class="status-inline is-warn">
            <Sparkles size={12} />
            <span>Spec ready for review</span>
          </span>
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
          <span class="status-inline is-done">
            <CheckCircle2 size={12} />
            <span>In progress</span>
          </span>
        {/if}
      </div>

      {#if onRefineGoal && !refiningOpen}
        <button
          type="button"
          class="refine-trigger-btn"
          onclick={() => (refiningOpen = true)}
        >
          <SlidersHorizontal size={11} />
          <span>Refine section</span>
        </button>
      {/if}
    </div>
  {/if}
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
    transition: border-color 0.22s ease, box-shadow 0.25s ease;
  }

  .goal-card.is-collapsed {
    gap: 7px;
    padding: 13px 18px;
  }

  .goal-card.is-absorbing {
    animation: goal-absorb-in 0.55s cubic-bezier(0.22, 1, 0.36, 1);
    box-shadow: 0 0 0 1px var(--accent-color), 0 8px 24px -12px var(--accent-soft);
  }

  @keyframes goal-absorb-in {
    0% {
      opacity: 0.6;
      transform: translateY(8px) scale(0.985);
    }
    100% {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .goal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    cursor: pointer;
  }

  .goal-head-left,
  .goal-head-right {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
    min-width: 0;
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

  .team-name-pill {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .rec-bot-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .goal-meta-text {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .updated-pill {
    padding: 1.5px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent-color);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
  }

  .goal-time {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .assign-btn {
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    transition: filter 0.14s ease, border-color 0.14s ease;
  }

  .assign-btn:hover:not(:disabled) {
    filter: brightness(1.08);
    border-color: var(--accent-color);
  }

  .expand-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }

  .expand-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .goal-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.42;
  }

  .goal-card.is-collapsed .goal-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .goal-summary {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .goal-rationale {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .refined-highlight {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12.5px;
    line-height: 1.45;
  }

  .refined-highlight.is-fresh .refined-tag {
    color: var(--text-strong);
    background: var(--accent-border);
  }

  .refined-tag {
    padding: 1.5px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--accent-color);
    background: var(--accent-soft);
    flex-shrink: 0;
  }

  .refined-note {
    color: var(--text-primary);
  }

  .refine-form {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-top: 6px;
  }

  .refine-input {
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .refine-input:focus {
    border-color: var(--accent-border);
  }

  .refine-input.is-sec {
    width: 130px;
  }

  .refine-input.is-delta {
    flex: 1;
    min-width: 160px;
  }

  .refine-submit-btn {
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .refine-submit-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .refine-cancel-btn {
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    cursor: pointer;
  }

  .goal-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .goal-footer-left {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1;
    min-width: 0;
  }

  .grill-bar {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding: 0;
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

  .status-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    font-weight: 500;
  }

  .status-inline.is-done {
    color: #22c55e;
  }

  .status-inline.is-warn {
    color: #f59e0b;
  }

  .refine-trigger-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease, border-color 0.14s ease;
  }

  .refine-trigger-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }
</style>
