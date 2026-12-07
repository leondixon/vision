<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    ChevronRight,
    ChevronDown,
    SlidersHorizontal,
    X
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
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
    onStartImplement?: () => void;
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
    onStartImplement,
    onRefineGoal
  }: Props = $props();

  let localExpanded = $state(true);
  let refiningOpen = $state(false);
  let refineSection = $state('');
  let refineDelta = $state('');
  let quotedExcerpt = $state('');
  let refiningBusy = $state(false);
  let bodyEl: HTMLDivElement | undefined = $state();
  let refineInputEl: HTMLInputElement | undefined = $state();

  const isExpanded = $derived(expanded ?? localExpanded);
  const refineSecDraftKey = $derived(`goal-refine-sec:${store.activeThreadId ?? 't'}`);
  const refineDeltaDraftKey = $derived(`goal-refine:${store.activeThreadId ?? 't'}`);
  let loadedRefineKey: string | null = null;
  $effect(() => {
    const key = refineDeltaDraftKey;
    if (key !== loadedRefineKey) {
      loadedRefineKey = key;
      refineSection = untrack(() => store.getDraft(refineSecDraftKey));
      refineDelta = untrack(() => store.getDraft(key));
    }
  });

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
  const showAssignTeam = $derived(
    Boolean(hasTeamRecommendation && !workflow.team_applied && onApplyTeam)
  );
  const goalVersion = $derived(workflow.goal_version ?? 1);
  const hasRefinement = $derived(goalVersion > 1 || Boolean(workflow.last_refined_note));

  const isWorking = $derived(
    workflow.stage !== 'done' &&
      (streaming || (workflow.stage === 'implementing' && openDecisionCount === 0))
  );
  const isNeedsInput = $derived(
    workflow.stage !== 'done' &&
      !isWorking &&
      (workflow.stage === 'grilling' || workflow.stage === 'spec_review' || openDecisionCount > 0)
  );

  async function handleSelectionComment(selectedText: string) {
    if (!onRefineGoal) return;
    quotedExcerpt = selectedText.replace(/\s+/g, ' ').trim();
    refineSection = '';
    refiningOpen = true;
    await tick();
    refineInputEl?.focus();
  }

  function closeRefineForm() {
    refiningOpen = false;
    quotedExcerpt = '';
  }

  async function submitRefineGoal(e?: SubmitEvent) {
    e?.preventDefault();
    if (!onRefineGoal || refiningBusy) return;
    const delta = refineDelta.trim();
    if (!delta) return;
    const quote = quotedExcerpt.trim();
    const clippedSection =
      quote.length > 44 ? `${quote.slice(0, 44).trimEnd()}…` : quote;
    const sec = refineSection.trim() || (quote ? clippedSection || 'Goal text' : 'Direction');
    const formattedQuote =
      quote.length > 220 ? `${quote.slice(0, 220).trimEnd()}…` : quote;
    const finalDelta = quote ? `Regarding "${formattedQuote}": ${delta}` : delta;
    refiningBusy = true;
    try {
      await onRefineGoal(sec, finalDelta);
      store.setDraft(refineSecDraftKey, '');
      store.setDraft(refineDeltaDraftKey, '');
      refineSection = '';
      refineDelta = '';
      quotedExcerpt = '';
      refiningOpen = false;
    } finally {
      refiningBusy = false;
    }
  }
</script>

<div class="goal-card" class:is-expanded={isExpanded} class:is-absorbing={recentlyAbsorbed}>
  <div class="goal-head">
    <button
      type="button"
      class="goal-row"
      class:has-sibling-actions={showAssignTeam}
      aria-expanded={isExpanded}
      aria-label={isExpanded ? `Collapse goal: ${workflow.goal}` : `Expand goal: ${workflow.goal}`}
      onclick={toggleExpand}
    >
      <span class="goal-row-left">
        <span
          class="status-dot"
          class:is-working={isWorking}
          class:is-warn={isNeedsInput}
          aria-hidden="true"
        ></span>

        <span class="goal-label">Goal</span>

        {#if hasRecommendedTeam}
          <span
            class="goal-team-inline"
            title={recommendedTeam && recommendedTeam.members.length > 0
              ? recommendedTeam.members.map((m) => m.name).join(', ')
              : undefined}
          >
            · {recommendedTeamName}
          </span>
        {/if}

        {#if displayedBots.length > 0}
          <span class="goal-bots-inline">
            {#each displayedBots as bot (bot.id)}
              <span class="inline-bot">
                <BotAvatar shape={bot.shape} color={bot.color} size={14} />
                <span>{bot.name}</span>
              </span>
            {/each}
          </span>
        {:else if displayedFallbackBotNames.length > 0}
          <span class="goal-bots-inline">· {displayedFallbackBotNames.join(', ')}</span>
        {/if}

        {#if !isExpanded}
          <span class="goal-preview" title={workflow.goal}>{workflow.goal}</span>
        {:else if hasRefinement}
          <span class="goal-meta-inline">· Updated{goalVersion > 1 ? ` v${goalVersion}` : ''}</span>
        {/if}
      </span>

      {#if !showAssignTeam}
        <span class="goal-row-right">
          <span class="goal-cta">
            <span>{isExpanded ? 'Collapse' : 'Expand'}</span>
            {#if isExpanded}
              <ChevronDown size={13} />
            {:else}
              <ChevronRight size={13} />
            {/if}
          </span>
        </span>
      {/if}
    </button>

    {#if showAssignTeam}
      <div class="goal-head-actions">
        <button
          type="button"
          class="assign-action"
          disabled={assigning}
          onclick={() => onApplyTeam?.()}
        >
          {assigning ? 'Assigning…' : 'Assign Team'}
        </button>

        <button
          type="button"
          class="goal-cta-btn"
          aria-expanded={isExpanded}
          aria-label={isExpanded ? 'Collapse goal details' : 'Expand goal details'}
          onclick={toggleExpand}
        >
          <span>{isExpanded ? 'Collapse' : 'Expand'}</span>
          {#if isExpanded}
            <ChevronDown size={13} />
          {:else}
            <ChevronRight size={13} />
          {/if}
        </button>
      </div>
    {/if}
  </div>

  {#if isExpanded}
    <div class="goal-body selectable" data-selection-bar-owner bind:this={bodyEl}>
      <SelectionCommentBar
        container={bodyEl}
        label="Quote in chat"
        icon="quote"
        onCommentSelection={(text) => store.quoteIntoChat('thread', text)}
        secondaryLabel={onRefineGoal ? 'Refine goal' : undefined}
        onSecondaryAction={onRefineGoal ? handleSelectionComment : undefined}
      />

      <div class="goal-title selectable">{workflow.goal}</div>

      <div class="goal-meta-row">
        <span>{difficultyLabel} · {riskLabel}</span>
        {#if recommendedTeam && recommendedTeam.members.length > 0}
          <span>· {recommendedTeam.members.map((m) => m.name).join(', ')}</span>
        {/if}
        {#if timestamp}
          <span class="goal-time">· {timestamp}</span>
        {/if}
      </div>

      {#if workflow.context_summary}
        <p class="goal-summary selectable">{workflow.context_summary}</p>
      {/if}

      {#if workflow.rationale}
        <p class="goal-rationale selectable">{workflow.rationale}</p>
      {/if}

      {#if workflow.last_refined_note}
        <div class="refined-highlight" class:is-fresh={recentlyAbsorbed}>
          <span class="refined-tag">
            Refined{workflow.last_refined_section ? ` · ${workflow.last_refined_section}` : ''}
          </span>
          <span class="refined-note selectable">{workflow.last_refined_note}</span>
        </div>
      {/if}

      {#if refiningOpen && onRefineGoal}
        <form class="refine-form" onsubmit={submitRefineGoal}>
          {#if quotedExcerpt}
            <div class="quote-chip" role="note" aria-label="Highlighted text to comment on">
              <span class="quote-chip-bar" aria-hidden="true"></span>
              <span class="quote-chip-text">“{quotedExcerpt}”</span>
              <button
                type="button"
                class="quote-chip-clear"
                aria-label="Remove highlighted quote"
                onclick={() => (quotedExcerpt = '')}
              >
                <X size={11} />
              </button>
            </div>
          {/if}
          <div class="refine-row">
            {#if !quotedExcerpt}
              <input
                type="text"
                class="refine-input is-sec selectable"
                aria-label="Goal section"
                placeholder="Section (e.g. Scope)"
                bind:value={refineSection}
                oninput={() => store.setDraft(refineSecDraftKey, refineSection)}
                disabled={refiningBusy}
                onkeydown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    closeRefineForm();
                  }
                }}
              />
            {/if}
            <input
              bind:this={refineInputEl}
              type="text"
              class="refine-input is-delta selectable"
              aria-label={quotedExcerpt ? 'Comment on highlighted text' : 'Proposed change to goal'}
              placeholder={quotedExcerpt ? 'Add your comment on this passage…' : 'Proposed change to goal…'}
              bind:value={refineDelta}
              oninput={() => store.setDraft(refineDeltaDraftKey, refineDelta)}
              disabled={refiningBusy}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  closeRefineForm();
                }
              }}
            />
            <button
              type="submit"
              class="refine-submit-btn"
              disabled={refiningBusy || !refineDelta.trim()}
            >
              {refiningBusy ? 'Adding…' : quotedExcerpt ? 'Comment' : 'Propose'}
            </button>
            <button
              type="button"
              class="refine-cancel-btn"
              disabled={refiningBusy}
              onclick={closeRefineForm}
            >
              Cancel
            </button>
          </div>
        </form>
      {/if}

      <div class="goal-footer">
        <div class="goal-footer-left">
          {#if workflow.stage === 'done'}
            <span class="status-inline">
              <span class="status-dot is-done" aria-hidden="true"></span>
              <span>Completed</span>
            </span>
          {:else if workflow.stage === 'grilling'}
            {#if openDecisionCount > 0}
              <button
                type="button"
                class="grill-bar"
                onclick={() => onStartGrill?.()}
                disabled={!onStartGrill}
              >
                <span class="gb-left">
                  <span class="status-dot is-warn" aria-hidden="true"></span>
                  <span class="gb-text">
                    {openDecisionCount} open {openDecisionCount === 1 ? 'decision' : 'decisions'}
                  </span>
                </span>
                {#if onStartGrill}
                  <span class="gb-action">
                    <span>Open Decisions</span>
                    <ChevronRight size={13} />
                  </span>
                {/if}
              </button>
            {:else}
              <div class="goal-settled-row">
                <span class="gb-left">
                  <span
                    class="status-dot"
                    class:is-working={streaming}
                    aria-hidden="true"
                  ></span>
                  <span class="gb-text">
                    {streaming ? 'Working…' : 'Decisions settled — ready to implement'}
                  </span>
                </span>
                {#if onStartImplement || onStartGrill}
                  <div class="goal-settled-actions">
                    {#if onStartImplement}
                      <button
                        type="button"
                        class="goal-primary-btn"
                        aria-label="Implement now without drafting a spec"
                        disabled={streaming}
                        onclick={() => onStartImplement?.()}
                      >
                        Implement Now
                      </button>
                    {/if}
                    {#if onStartGrill}
                      <button
                        type="button"
                        class="goal-secondary-btn"
                        aria-label="Draft spec before implementing"
                        disabled={streaming}
                        onclick={() => onStartGrill?.()}
                      >
                        Draft Spec
                      </button>
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}
          {:else if workflow.stage === 'spec_review'}
            <span class="status-inline">
              <span class="status-dot is-warn" aria-hidden="true"></span>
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
                <span class="status-dot is-warn" aria-hidden="true"></span>
                <span class="gb-text">
                  Paused · {openDecisionCount} open {openDecisionCount === 1 ? 'decision' : 'decisions'}
                </span>
              </span>
              {#if onStartGrill}
                <span class="gb-action">
                  <span>Open Decisions</span>
                  <ChevronRight size={13} />
                </span>
              {/if}
            </button>
          {:else}
            <span class="status-inline">
              <span class="status-dot is-working" aria-hidden="true"></span>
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
            <SlidersHorizontal size={11.5} />
            <span>Refine section</span>
          </button>
        {/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .goal-card {
    display: flex;
    flex-direction: column;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    overflow: hidden;
    transition: border-color 0.16s ease, background-color 0.16s ease;
  }

  .goal-card.is-absorbing {
    animation: goal-absorb-in 0.45s cubic-bezier(0.22, 1, 0.36, 1);
    border-color: var(--border-medium);
  }

  @keyframes goal-absorb-in {
    0% {
      opacity: 0.65;
      transform: translateY(6px);
    }
    100% {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .goal-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    transition: background-color 0.14s ease;
  }

  .goal-head:hover {
    background: var(--bg-surface-hover);
  }

  .goal-row {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .goal-row.has-sibling-actions {
    padding-right: 0;
  }

  .goal-row:focus-visible,
  .assign-action:focus-visible,
  .goal-cta-btn:focus-visible,
  .grill-bar:focus-visible,
  .goal-primary-btn:focus-visible,
  .goal-secondary-btn:focus-visible,
  .refine-trigger-btn:focus-visible,
  .refine-submit-btn:focus-visible,
  .refine-cancel-btn:focus-visible,
  .refine-input:focus-visible,
  .quote-chip-clear:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: -2px;
  }

  .goal-row-left {
    min-width: 0;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-strong);
    flex-shrink: 0;
  }

  .status-dot.is-working {
    background: #3b82f6;
    animation: goal-dot-pulse 1.4s ease-in-out infinite;
  }

  .status-dot.is-warn {
    background: #f59e0b;
  }

  .status-dot.is-done {
    background: #22c55e;
  }

  @keyframes goal-dot-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.4;
      transform: scale(0.82);
    }
  }

  .goal-label {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .goal-team-inline,
  .goal-meta-inline {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .goal-bots-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .inline-bot {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }

  .goal-preview {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .goal-row-right,
  .goal-head-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .goal-head-actions {
    padding-right: 14px;
  }

  .assign-action {
    padding: 2px 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .assign-action:hover:not(:disabled) {
    opacity: 0.78;
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .assign-action:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .goal-cta,
  .goal-cta-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    transition: color 0.14s ease;
  }

  .goal-cta-btn {
    padding: 2px 0;
    border: none;
    background: transparent;
    cursor: pointer;
  }

  .goal-head:hover .goal-cta,
  .goal-cta-btn:hover {
    color: var(--text-strong);
  }

  .goal-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-top: 1px solid var(--border-subtle);
    user-select: text;
  }

  .goal-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.44;
  }

  .goal-meta-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .goal-time {
    color: var(--text-secondary);
    white-space: nowrap;
  }

  .goal-summary {
    margin: 0;
    font-size: 13px;
    line-height: 1.54;
    color: var(--text-primary);
  }

  .goal-rationale {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-primary);
  }

  .refined-highlight {
    display: flex;
    align-items: baseline;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12.5px;
    line-height: 1.48;
  }

  .refined-tag {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-strong);
    flex-shrink: 0;
  }

  .refined-highlight.is-fresh .refined-tag {
    color: var(--text-strong);
  }

  .refined-note {
    color: var(--text-primary);
  }

  .refine-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 4px;
  }

  .refine-row {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .quote-chip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px 6px 10px;
    border-radius: 8px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-primary);
  }

  .quote-chip-bar {
    width: 2px;
    align-self: stretch;
    border-radius: 999px;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .quote-chip-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .quote-chip-clear {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    flex-shrink: 0;
    transition: color 0.14s ease, background-color 0.14s ease;
  }

  .quote-chip-clear:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .refine-input {
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 12px;
  }

  .refine-input:focus {
    border-color: var(--border-medium);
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
    border-radius: 8px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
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
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    cursor: pointer;
    transition: color 0.14s ease, border-color 0.14s ease;
  }

  .refine-cancel-btn:hover:not(:disabled) {
    color: var(--text-strong);
    border-color: var(--border-medium);
  }

  .goal-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding-top: 10px;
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
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    text-align: left;
    transition: color 0.14s ease;
  }

  .grill-bar:hover:not(:disabled) {
    color: var(--text-strong);
  }

  .grill-bar:disabled {
    cursor: default;
  }

  .gb-left,
  .gb-action {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .gb-text {
    color: var(--text-primary);
    font-weight: 500;
  }

  .gb-action {
    gap: 2px;
    color: var(--text-secondary);
    transition: color 0.14s ease;
  }

  .grill-bar:hover:not(:disabled) .gb-action {
    color: var(--text-strong);
  }

  .goal-settled-row {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 12px;
  }

  .goal-settled-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .goal-primary-btn,
  .goal-secondary-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 10px;
    border-radius: 7px;
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease, filter 0.14s ease;
  }

  .goal-primary-btn {
    border: 1px solid rgba(34, 197, 94, 0.36);
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .goal-primary-btn:hover:not(:disabled) {
    filter: brightness(1.1);
  }

  .goal-secondary-btn {
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
  }

  .goal-secondary-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .goal-primary-btn:disabled,
  .goal-secondary-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .status-inline {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .refine-trigger-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .refine-trigger-btn:hover {
    color: var(--text-strong);
  }
</style>
