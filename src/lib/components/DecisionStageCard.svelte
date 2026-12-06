<script lang="ts">
  import {
    Check,
    MessageSquare,
    ChevronRight,
    ChevronDown,
    SlidersHorizontal,
    X
  } from 'lucide-svelte';
  import type { ThreadDecision } from '../types';

  interface Props {
    category: 'product' | 'technical';
    decisions: ThreadDecision[];
    expanded: boolean;
    recentlyAbsorbed?: boolean;
    highlightedSection?: string | null;
    onToggleExpand: () => void;
    onOpenDecision: (dec: ThreadDecision) => void;
    onResolveDecision: (decId: string, resolution: string) => Promise<unknown> | void;
    onProposeRefinement?: (section: string, proposedChange: string) => Promise<unknown> | void;
    onOpenAllDecisions?: () => void;
  }

  let {
    category,
    decisions,
    expanded,
    recentlyAbsorbed = false,
    highlightedSection = null,
    onToggleExpand,
    onOpenDecision,
    onResolveDecision,
    onProposeRefinement,
    onOpenAllDecisions
  }: Props = $props();

  let resolvingId = $state<string | null>(null);
  let resolutionDraft = $state('');
  let resolvingBusy = $state(false);
  let proposingOpen = $state(false);
  let proposeSection = $state('');
  let proposeChange = $state('');
  let proposingBusy = $state(false);

  const openItems = $derived(decisions.filter((d) => d.status !== 'resolved'));
  const resolvedItems = $derived(decisions.filter((d) => d.status === 'resolved'));
  const isProduct = $derived(category === 'product');
  const titleLabel = $derived(isProduct ? 'Product Decisions' : 'Technical Decisions');

  const countSummary = $derived.by(() => {
    if (openItems.length > 0 && resolvedItems.length > 0) {
      return `${openItems.length} open · ${resolvedItems.length} decided`;
    }
    if (openItems.length > 0) {
      return `${openItems.length} open`;
    }
    return `All ${resolvedItems.length} decided`;
  });

  const collapsedPreview = $derived.by(() => {
    if (openItems.length > 0) {
      const first = openItems[0].title;
      return openItems.length > 1
        ? `Next: ${first} (+${openItems.length - 1} more)`
        : `Next: ${first}`;
    }
    if (resolvedItems.length > 0) {
      return resolvedItems
        .slice(0, 3)
        .map((d) => d.title)
        .join(' · ');
    }
    return '';
  });

  function isHighlightedRow(dec: ThreadDecision): boolean {
    if (!recentlyAbsorbed || !highlightedSection) return false;
    const sec = highlightedSection.trim().toLowerCase();
    return (
      dec.title.trim().toLowerCase() === sec ||
      (dec.refines_section ?? '').trim().toLowerCase() === sec
    );
  }

  function impactLabel(dec: ThreadDecision): string | null {
    if (!dec.refines_layer) return null;
    if (dec.refines_layer === 'goal') return 'refined Goal';
    if (dec.refines_layer === 'product') return 'refined Product';
    if (dec.refines_layer === 'technical') return 'refined Technical';
    return null;
  }

  async function submitResolve(decId: string, e?: SubmitEvent) {
    e?.preventDefault();
    if (resolvingBusy) return;
    resolvingBusy = true;
    try {
      await onResolveDecision(decId, resolutionDraft.trim() || 'Approved');
      resolvingId = null;
      resolutionDraft = '';
    } finally {
      resolvingBusy = false;
    }
  }

  async function submitProposal(e?: SubmitEvent) {
    e?.preventDefault();
    if (!onProposeRefinement || proposingBusy) return;
    const sec = proposeSection.trim() || (isProduct ? 'Behavior' : 'Architecture');
    const delta = proposeChange.trim();
    if (!delta) return;
    proposingBusy = true;
    try {
      await onProposeRefinement(sec, delta);
      proposeSection = '';
      proposeChange = '';
      proposingOpen = false;
    } finally {
      proposingBusy = false;
    }
  }
</script>

<div
  class="stage-decision-card"
  class:is-expanded={expanded}
  class:is-absorbing={recentlyAbsorbed}
>
  <button
    type="button"
    class="sdc-row-head"
    aria-expanded={expanded}
    aria-label={expanded
      ? `Collapse ${titleLabel} (${countSummary})`
      : `Expand ${titleLabel} (${countSummary})`}
    onclick={onToggleExpand}
  >
    <span class="sdc-head-left">
      <span
        class="sdc-status-dot"
        class:is-open={openItems.length > 0}
        class:is-done={openItems.length === 0}
        aria-hidden="true"
      ></span>

      <span class="sdc-title">{titleLabel}</span>
      <span class="sdc-count">· {countSummary}</span>

      {#if recentlyAbsorbed}
        <span class="sdc-updated-inline">· Updated</span>
      {/if}

      {#if !expanded && collapsedPreview}
        <span class="sdc-preview" title={collapsedPreview}>{collapsedPreview}</span>
      {/if}
    </span>

    <span class="sdc-head-right">
      <span class="sdc-cta">
        <span>{expanded ? 'Collapse' : 'Expand'}</span>
        {#if expanded}
          <ChevronDown size={13} />
        {:else}
          <ChevronRight size={13} />
        {/if}
      </span>
    </span>
  </button>

  {#if expanded}
    <div class="sdc-body">
      <div class="sdc-list">
        {#each openItems as dec (dec.id)}
          <div class="sdc-row is-open" class:is-highlighted={isHighlightedRow(dec)}>
            <div class="sdc-row-main">
              <div class="sdc-row-title-line">
                <span class="sdc-dot is-open" aria-hidden="true"></span>
                <span class="sdc-row-title selectable">{dec.title}</span>
                {#if dec.refines_section}
                  <span class="sdc-sec-tag">· {dec.refines_section}</span>
                {/if}
              </div>
              {#if dec.summary}
                <p class="sdc-row-sub selectable">{dec.summary}</p>
              {/if}
            </div>

            <div class="sdc-row-actions">
              {#if resolvingId !== dec.id}
                <button
                  type="button"
                  class="sdc-btn is-decide"
                  onclick={() => {
                    resolvingId = dec.id;
                    resolutionDraft = '';
                  }}
                >
                  <Check size={11} />
                  <span>Decide</span>
                </button>
                <button
                  type="button"
                  class="sdc-action-link"
                  onclick={() => onOpenDecision(dec)}
                >
                  <MessageSquare size={11.5} />
                  <span>{dec.message_count > 0 ? `Discuss (${dec.message_count})` : 'Discuss'}</span>
                  <ChevronRight size={12} />
                </button>
              {/if}
            </div>

            {#if resolvingId === dec.id}
              <form class="sdc-resolve-form" onsubmit={(e) => submitResolve(dec.id, e)}>
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  type="text"
                  class="sdc-resolve-input selectable"
                  aria-label="Decision resolution"
                  autofocus
                  placeholder="Type decision or leave blank to approve…"
                  bind:value={resolutionDraft}
                  disabled={resolvingBusy}
                  onkeydown={(e) => {
                    if (e.key === 'Escape') {
                      e.stopPropagation();
                      resolvingId = null;
                    }
                  }}
                />
                <button type="submit" class="sdc-confirm-btn" disabled={resolvingBusy}>
                  <Check size={11.5} />
                  <span>{resolvingBusy ? 'Saving…' : 'Confirm'}</span>
                </button>
                <button
                  type="button"
                  class="sdc-icon-cancel"
                  aria-label="Cancel"
                  disabled={resolvingBusy}
                  onclick={() => (resolvingId = null)}
                >
                  <X size={12} />
                </button>
              </form>
            {/if}
          </div>
        {/each}

        {#each resolvedItems as dec (dec.id)}
          {@const impact = impactLabel(dec)}
          <div class="sdc-row is-resolved" class:is-highlighted={isHighlightedRow(dec)}>
            <div class="sdc-row-main">
              <div class="sdc-row-title-line">
                <span class="sdc-check-icon" aria-hidden="true">
                  <Check size={12} />
                </span>
                <span class="sdc-row-title selectable">{dec.title}</span>
                {#if impact}
                  <span class="sdc-impact-tag">· {impact}</span>
                {/if}
              </div>
              {#if dec.resolution}
                <p class="sdc-row-sub selectable">{dec.resolution}</p>
              {/if}
            </div>

            <div class="sdc-row-actions">
              <button
                type="button"
                class="sdc-action-link"
                onclick={() => onOpenDecision(dec)}
              >
                <span>View</span>
                <ChevronRight size={12} />
              </button>
            </div>
          </div>
        {/each}
      </div>

      {#if proposingOpen && onProposeRefinement}
        <form class="sdc-propose-form" onsubmit={submitProposal}>
          <input
            type="text"
            class="sdc-propose-input is-sec selectable"
            aria-label="Decision section"
            placeholder={isProduct ? 'Section (e.g. UX)' : 'Section (e.g. Storage)'}
            bind:value={proposeSection}
            disabled={proposingBusy}
          />
          <input
            type="text"
            class="sdc-propose-input is-delta selectable"
            aria-label="Proposed change"
            placeholder="Proposed change to {isProduct ? 'product' : 'technical'} decision…"
            bind:value={proposeChange}
            disabled={proposingBusy}
          />
          <button
            type="submit"
            class="sdc-confirm-btn"
            disabled={proposingBusy || !proposeChange.trim()}
          >
            {proposingBusy ? 'Adding…' : 'Propose'}
          </button>
          <button
            type="button"
            class="sdc-icon-cancel"
            aria-label="Cancel"
            disabled={proposingBusy}
            onclick={() => (proposingOpen = false)}
          >
            <X size={12} />
          </button>
        </form>
      {/if}

      {#if (onProposeRefinement && !proposingOpen) || onOpenAllDecisions}
        <div class="sdc-footer">
          {#if onProposeRefinement && !proposingOpen}
            <button
              type="button"
              class="sdc-footer-link"
              onclick={() => (proposingOpen = true)}
            >
              <SlidersHorizontal size={11.5} />
              <span>Propose change</span>
            </button>
          {/if}
          {#if onOpenAllDecisions}
            <button
              type="button"
              class="sdc-footer-link is-right"
              onclick={() => onOpenAllDecisions?.()}
            >
              <span>Manage in Decisions</span>
              <ChevronRight size={13} />
            </button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .stage-decision-card {
    display: flex;
    flex-direction: column;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    overflow: hidden;
    transition: border-color 0.16s ease, background-color 0.16s ease;
  }

  .stage-decision-card.is-absorbing {
    animation: sdc-absorb-in 0.45s cubic-bezier(0.22, 1, 0.36, 1);
    border-color: var(--border-medium);
  }

  @keyframes sdc-absorb-in {
    0% {
      opacity: 0.65;
      transform: translateY(6px);
    }
    100% {
      opacity: 1;
      transform: translateY(0);
    }
  }

  .sdc-row-head {
    width: 100%;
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
    transition: background-color 0.14s ease;
  }

  .sdc-row-head:hover {
    background: var(--bg-surface-hover);
  }

  .sdc-row-head:focus-visible,
  .sdc-btn:focus-visible,
  .sdc-action-link:focus-visible,
  .sdc-confirm-btn:focus-visible,
  .sdc-icon-cancel:focus-visible,
  .sdc-footer-link:focus-visible,
  .sdc-resolve-input:focus-visible,
  .sdc-propose-input:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: -2px;
  }

  .sdc-head-left {
    min-width: 0;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .sdc-status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-strong);
    flex-shrink: 0;
  }

  .sdc-status-dot.is-open {
    background: #f59e0b;
  }

  .sdc-status-dot.is-done {
    background: #22c55e;
  }

  .sdc-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .sdc-count,
  .sdc-updated-inline {
    font-size: 12px;
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .sdc-preview {
    font-size: 12.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
    flex: 1;
  }

  .sdc-head-right {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .sdc-cta {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    transition: color 0.14s ease;
  }

  .sdc-row-head:hover .sdc-cta {
    color: var(--text-strong);
  }

  .sdc-body {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 14px 12px;
    border-top: 1px solid var(--border-subtle);
  }

  .sdc-list {
    display: flex;
    flex-direction: column;
  }

  .sdc-row {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 9px 0;
    border-top: 1px solid var(--border-subtle);
    transition: background-color 0.16s ease;
  }

  .sdc-row:first-child {
    border-top: none;
  }

  .sdc-row.is-highlighted {
    background: var(--bg-surface-hover);
    margin: 0 -8px;
    padding: 9px 8px;
    border-radius: 8px;
  }

  .sdc-row-main {
    flex: 1;
    min-width: 200px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .sdc-row-title-line {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .sdc-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
    background: var(--text-muted);
  }

  .sdc-dot.is-open {
    background: #f59e0b;
  }

  .sdc-check-icon {
    display: inline-flex;
    align-items: center;
    color: #22c55e;
    flex-shrink: 0;
  }

  .sdc-row-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .sdc-row.is-resolved .sdc-row-title {
    font-weight: 500;
    color: var(--text-primary);
  }

  .sdc-sec-tag,
  .sdc-impact-tag {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .sdc-row-sub {
    margin: 0 0 0 13px;
    font-size: 12px;
    line-height: 1.44;
    color: var(--text-secondary);
  }

  .sdc-row-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .sdc-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease, opacity 0.14s ease;
  }

  .sdc-btn.is-decide {
    background: var(--text-strong);
    border-color: transparent;
    color: var(--bg-chat);
    font-weight: 600;
  }

  .sdc-btn.is-decide:hover {
    opacity: 0.88;
  }

  .sdc-action-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .sdc-action-link:hover {
    color: var(--text-strong);
  }

  .sdc-resolve-form,
  .sdc-propose-form {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-top: 6px;
  }

  .sdc-resolve-input,
  .sdc-propose-input {
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 12px;
  }

  .sdc-resolve-input {
    flex: 1;
    min-width: 160px;
  }

  .sdc-propose-input.is-sec {
    width: 130px;
  }

  .sdc-propose-input.is-delta {
    flex: 1;
    min-width: 160px;
  }

  .sdc-resolve-input:focus,
  .sdc-propose-input:focus {
    border-color: var(--border-medium);
  }

  .sdc-confirm-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 30px;
    padding: 0 11px;
    border-radius: 8px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .sdc-confirm-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .sdc-icon-cancel {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
    transition: background-color 0.14s ease, color 0.14s ease;
  }

  .sdc-icon-cancel:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .sdc-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .sdc-footer-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .sdc-footer-link:hover {
    color: var(--text-strong);
  }

  .sdc-footer-link.is-right {
    margin-left: auto;
  }
</style>
