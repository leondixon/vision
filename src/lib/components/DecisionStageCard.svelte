<script lang="ts">
  import {
    Layers,
    Cpu,
    Check,
    MessageSquare,
    ArrowRight,
    ChevronDown,
    ChevronUp,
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
      return openItems.length > 1 ? `Next: ${first} (+${openItems.length - 1} more)` : `Next: ${first}`;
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
  class:is-product={isProduct}
  class:is-technical={!isProduct}
  class:is-collapsed={!expanded}
  class:is-absorbing={recentlyAbsorbed}
>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="sdc-head" onclick={onToggleExpand}>
    <div class="sdc-head-left">
      <span class="sdc-badge" class:is-product={isProduct} class:is-technical={!isProduct}>
        {#if isProduct}
          <Layers size={11.5} />
        {:else}
          <Cpu size={11.5} />
        {/if}
        <span>{titleLabel}</span>
      </span>

      <span class="sdc-count" class:is-done={openItems.length === 0}>
        {#if openItems.length === 0}
          <Check size={11} />
        {/if}
        <span>{countSummary}</span>
      </span>

      {#if recentlyAbsorbed}
        <span class="sdc-updated-pill">Updated</span>
      {/if}
    </div>

    <div class="sdc-head-right">
      <button
        type="button"
        class="sdc-expand-btn"
        aria-expanded={expanded}
        onclick={(e) => {
          e.stopPropagation();
          onToggleExpand();
        }}
      >
        <span>{expanded ? 'Collapse' : 'Expand'}</span>
        {#if expanded}
          <ChevronUp size={12} />
        {:else}
          <ChevronDown size={12} />
        {/if}
      </button>
    </div>
  </div>

  {#if !expanded}
    {#if collapsedPreview}
      <div class="sdc-preview">{collapsedPreview}</div>
    {/if}
  {:else}
    <div class="sdc-list">
      {#each openItems as dec (dec.id)}
        <div class="sdc-row is-open" class:is-highlighted={isHighlightedRow(dec)}>
          <div class="sdc-row-main">
            <div class="sdc-row-title-line">
              <span
                class="sdc-dot"
                class:is-product={isProduct}
                class:is-technical={!isProduct}
                aria-hidden="true"
              ></span>
              <span class="sdc-row-title">{dec.title}</span>
              {#if dec.refines_section}
                <span class="sdc-sec-tag">{dec.refines_section}</span>
              {/if}
            </div>
            {#if dec.summary}
              <p class="sdc-row-sub">{dec.summary}</p>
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
                class="sdc-btn"
                onclick={() => onOpenDecision(dec)}
              >
                <MessageSquare size={11} />
                <span>{dec.message_count > 0 ? `Discuss (${dec.message_count})` : 'Discuss'}</span>
                <ArrowRight size={11} />
              </button>
            {/if}
          </div>

          {#if resolvingId === dec.id}
            <form class="sdc-resolve-form" onsubmit={(e) => submitResolve(dec.id, e)}>
              <!-- svelte-ignore a11y_autofocus -->
              <input
                type="text"
                class="sdc-resolve-input selectable"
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
              <span class="sdc-row-title">{dec.title}</span>
              {#if impact}
                <span class="sdc-impact-tag">{impact}</span>
              {/if}
            </div>
            {#if dec.resolution}
              <p class="sdc-row-sub">{dec.resolution}</p>
            {/if}
          </div>

          <div class="sdc-row-actions">
            <button type="button" class="sdc-btn is-quiet" onclick={() => onOpenDecision(dec)}>
              <span>View</span>
              <ArrowRight size={11} />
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
          placeholder={isProduct ? 'Section (e.g. UX)' : 'Section (e.g. Storage)'}
          bind:value={proposeSection}
          disabled={proposingBusy}
        />
        <input
          type="text"
          class="sdc-propose-input is-delta selectable"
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

    <div class="sdc-footer">
      {#if onProposeRefinement && !proposingOpen}
        <button
          type="button"
          class="sdc-footer-btn"
          onclick={() => (proposingOpen = true)}
        >
          <SlidersHorizontal size={11} />
          <span>Propose change</span>
        </button>
      {/if}
      {#if onOpenAllDecisions}
        <button type="button" class="sdc-footer-link" onclick={() => onOpenAllDecisions?.()}>
          <span>Manage in Decisions</span>
          <ArrowRight size={11} />
        </button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .stage-decision-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 15px 18px;
    border-radius: 18px;
    color: var(--text-primary);
    transition: border-color 0.22s ease, box-shadow 0.25s ease;
  }

  .stage-decision-card.is-collapsed {
    gap: 6px;
    padding: 13px 18px;
  }

  .stage-decision-card.is-product {
    background: linear-gradient(180deg, rgba(245, 158, 11, 0.09), var(--bg-surface) 38%);
    border: 1px solid rgba(245, 158, 11, 0.28);
  }

  .stage-decision-card.is-technical {
    background: linear-gradient(180deg, rgba(139, 92, 246, 0.1), var(--bg-surface) 38%);
    border: 1px solid rgba(139, 92, 246, 0.28);
  }

  .stage-decision-card.is-absorbing.is-product {
    animation: sdc-absorb-in 0.55s cubic-bezier(0.22, 1, 0.36, 1);
    box-shadow: 0 0 0 1px rgba(245, 158, 11, 0.55), 0 8px 24px -12px rgba(245, 158, 11, 0.25);
  }

  .stage-decision-card.is-absorbing.is-technical {
    animation: sdc-absorb-in 0.55s cubic-bezier(0.22, 1, 0.36, 1);
    box-shadow: 0 0 0 1px rgba(139, 92, 246, 0.55), 0 8px 24px -12px rgba(139, 92, 246, 0.25);
  }

  @keyframes sdc-absorb-in {
    0% {
      opacity: 0.6;
      transform: translateY(8px) scale(0.985);
    }
    100% {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .sdc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    cursor: pointer;
  }

  .sdc-head-left,
  .sdc-head-right {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .sdc-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .sdc-badge.is-product {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.12);
    border: 1px solid rgba(245, 158, 11, 0.28);
  }

  .sdc-badge.is-technical {
    color: #a78bfa;
    background: rgba(139, 92, 246, 0.14);
    border: 1px solid rgba(139, 92, 246, 0.3);
  }

  :global(:root[data-theme='light']) .sdc-badge.is-technical {
    color: #6d28d9;
  }

  .sdc-count {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .sdc-count.is-done {
    color: #22c55e;
    font-weight: 500;
  }

  .sdc-updated-pill {
    padding: 1.5px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: var(--text-strong);
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
  }

  .sdc-expand-btn {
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

  .sdc-expand-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .sdc-preview {
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    transition: background-color 0.2s ease;
  }

  .sdc-row.is-highlighted {
    background: var(--accent-soft);
    margin: 0 -8px;
    padding: 9px 8px;
    border-radius: 10px;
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
    gap: 6px;
    flex-wrap: wrap;
  }

  .sdc-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .sdc-dot.is-product {
    background: #f59e0b;
  }

  .sdc-dot.is-technical {
    background: #a78bfa;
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
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .sdc-row-sub {
    margin: 0 0 0 12px;
    font-size: 12px;
    line-height: 1.44;
    color: var(--text-secondary);
  }

  .sdc-row-actions {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .sdc-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 26px;
    padding: 0 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .sdc-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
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

  .sdc-btn.is-quiet {
    background: transparent;
    color: var(--text-secondary);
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
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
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
    height: 28px;
    padding: 0 11px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 11.5px;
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
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .sdc-icon-cancel:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .sdc-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .sdc-footer-btn,
  .sdc-footer-link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    cursor: pointer;
  }

  .sdc-footer-btn {
    padding: 3px 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-weight: 500;
  }

  .sdc-footer-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .sdc-footer-link {
    margin-left: auto;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .sdc-footer-link:hover {
    color: var(--text-strong);
  }
</style>
