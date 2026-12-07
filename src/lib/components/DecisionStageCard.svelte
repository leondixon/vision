<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    Check,
    MessageSquare,
    ChevronRight,
    ChevronDown,
    SlidersHorizontal,
    X
  } from 'lucide-svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
  import { store } from '../stores/app.svelte';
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
  let quotedExcerpt = $state('');
  let proposingBusy = $state(false);
  let bodyEl: HTMLDivElement | undefined = $state();
  let proposeInputEl: HTMLInputElement | undefined = $state();

  const partitioned = $derived.by(() => {
    const open: ThreadDecision[] = [];
    const resolved: ThreadDecision[] = [];
    for (const d of decisions) {
      if (d.status === 'resolved') resolved.push(d);
      else open.push(d);
    }
    return { open, resolved };
  });
  const openItems = $derived(partitioned.open);
  const resolvedItems = $derived(partitioned.resolved);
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
    if (expanded) return '';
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

  const proposeSecDraftKey = $derived(`stage-propose-sec:${store.activeThreadId ?? 't'}:${category}`);
  const proposeChangeDraftKey = $derived(`stage-propose:${store.activeThreadId ?? 't'}:${category}`);

  async function submitResolve(decId: string, e?: SubmitEvent) {
    e?.preventDefault();
    if (resolvingBusy) return;
    resolvingBusy = true;
    try {
      await onResolveDecision(decId, resolutionDraft.trim() || 'Approved');
      store.setDraft(`dec-resolve:${decId}`, '');
      resolvingId = null;
      resolutionDraft = '';
    } finally {
      resolvingBusy = false;
    }
  }

  async function handleSelectionComment(selectedText: string) {
    if (!onProposeRefinement) return;
    quotedExcerpt = selectedText.replace(/\s+/g, ' ').trim();
    proposeSection = '';
    proposingOpen = true;
    await tick();
    proposeInputEl?.focus();
  }

  function closeProposeForm() {
    proposingOpen = false;
    quotedExcerpt = '';
    proposeSection = '';
    proposeChange = '';
  }

  async function submitProposal(e?: SubmitEvent) {
    e?.preventDefault();
    if (!onProposeRefinement || proposingBusy) return;
    const delta = proposeChange.trim();
    if (!delta) return;
    const quote = quotedExcerpt.trim();
    const clippedSection =
      quote.length > 44 ? `${quote.slice(0, 44).trimEnd()}…` : quote;
    const fallbackSec = isProduct ? 'Behavior' : 'Architecture';
    const sec = proposeSection.trim() || (quote ? clippedSection || fallbackSec : fallbackSec);
    const formattedQuote =
      quote.length > 220 ? `${quote.slice(0, 220).trimEnd()}…` : quote;
    const finalDelta = quote ? `Regarding "${formattedQuote}": ${delta}` : delta;
    proposingBusy = true;
    try {
      await onProposeRefinement(sec, finalDelta);
      store.setDraft(proposeSecDraftKey, '');
      store.setDraft(proposeChangeDraftKey, '');
      proposeSection = '';
      proposeChange = '';
      quotedExcerpt = '';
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
    <div class="sdc-body selectable" data-selection-bar-owner bind:this={bodyEl}>
      <SelectionCommentBar
        container={bodyEl}
        label="Quote in chat"
        icon="quote"
        onCommentSelection={(text) => store.quoteIntoChat('thread', text)}
        secondaryLabel={onProposeRefinement ? 'Propose change' : undefined}
        onSecondaryAction={onProposeRefinement ? handleSelectionComment : undefined}
      />

      <div class="sdc-list">
        {#each openItems as dec (dec.id)}
          <div class="sdc-row is-open" class:is-highlighted={isHighlightedRow(dec)}>
            <div class="sdc-row-main">
              <div class="sdc-row-title-line">
                <span class="sdc-dot is-open" aria-hidden="true"></span>
                <span class="sdc-status-label">Open</span>
                <span class="sdc-row-title selectable">{dec.title}</span>
                {#if dec.refines_section}
                  <span class="sdc-sec-tag">· {dec.refines_section}</span>
                {/if}
              </div>
              {#if dec.summary}
                <p class="sdc-row-sub selectable">{dec.summary}</p>
              {/if}
            </div>

            {#if resolvingId !== dec.id}
              <div class="sdc-row-actions">
                <button
                  type="button"
                  class="sdc-action-link"
                  onclick={() => onOpenDecision(dec)}
                >
                  <MessageSquare size={11.5} />
                  <span>{dec.message_count > 0 ? `Discuss (${dec.message_count})` : 'Discuss'}</span>
                  <ChevronRight size={12} />
                </button>
                <button
                  type="button"
                  class="sdc-btn is-decide"
                  onclick={() => {
                    resolvingId = dec.id;
                    resolutionDraft = untrack(() => store.getDraft(`dec-resolve:${dec.id}`));
                  }}
                >
                  <Check size={11} />
                  <span>Decide</span>
                </button>
              </div>
            {/if}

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
                  oninput={() => store.setDraft(`dec-resolve:${dec.id}`, resolutionDraft)}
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
                <span class="sdc-status-label">Resolved</span>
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
                <span>View decision</span>
                <ChevronRight size={12} />
              </button>
            </div>
          </div>
        {/each}
      </div>

      {#if proposingOpen && onProposeRefinement}
        <form class="sdc-propose-form" onsubmit={submitProposal}>
          {#if quotedExcerpt}
            <div class="sdc-quote-chip" role="note" aria-label="Highlighted text to comment on">
              <span class="sdc-quote-bar" aria-hidden="true"></span>
              <span class="sdc-quote-text">“{quotedExcerpt}”</span>
              <button
                type="button"
                class="sdc-quote-clear"
                aria-label="Remove highlighted quote"
                onclick={() => (quotedExcerpt = '')}
              >
                <X size={11} />
              </button>
            </div>
          {/if}
          <div class="sdc-propose-row">
            {#if !quotedExcerpt}
              <input
                type="text"
                class="sdc-propose-input is-sec selectable"
                aria-label="Decision section"
                placeholder={isProduct ? 'Section (e.g. UX)' : 'Section (e.g. Storage)'}
                bind:value={proposeSection}
                oninput={() => store.setDraft(proposeSecDraftKey, proposeSection)}
                disabled={proposingBusy}
                onkeydown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    closeProposeForm();
                  }
                }}
              />
            {/if}
            <input
              bind:this={proposeInputEl}
              type="text"
              class="sdc-propose-input is-delta selectable"
              aria-label={quotedExcerpt ? 'Comment on highlighted decision text' : 'Proposed change'}
              placeholder={quotedExcerpt
                ? 'Add your comment on this passage…'
                : `Proposed change to ${isProduct ? 'product' : 'technical'} decision…`}
              bind:value={proposeChange}
              oninput={() => store.setDraft(proposeChangeDraftKey, proposeChange)}
              disabled={proposingBusy}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  closeProposeForm();
                }
              }}
            />
            <button
              type="submit"
              class="sdc-confirm-btn"
              disabled={proposingBusy || !proposeChange.trim()}
            >
              {proposingBusy ? 'Adding…' : quotedExcerpt ? 'Comment' : 'Propose'}
            </button>
            <button
              type="button"
              class="sdc-icon-cancel"
              aria-label="Cancel"
              disabled={proposingBusy}
              onclick={closeProposeForm}
            >
              <X size={12} />
            </button>
          </div>
        </form>
      {/if}

      {#if (onProposeRefinement && !proposingOpen) || onOpenAllDecisions}
        <div class="sdc-footer">
          {#if onProposeRefinement && !proposingOpen}
            <button
              type="button"
              class="sdc-footer-link"
              onclick={() => {
                proposingOpen = true;
                proposeSection = untrack(() => store.getDraft(proposeSecDraftKey));
                proposeChange = untrack(() => store.getDraft(proposeChangeDraftKey));
              }}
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
    gap: 6px;
    border-radius: 0;
    background: transparent;
    border: none;
    color: var(--text-primary);
    overflow: visible;
  }

  .stage-decision-card.is-absorbing {
    animation: sdc-absorb-in 0.45s cubic-bezier(0.22, 1, 0.36, 1);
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
    padding: 4px 2px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .sdc-row-head:hover {
    background: transparent;
  }

  .sdc-row-head:focus-visible,
  .sdc-btn:focus-visible,
  .sdc-action-link:focus-visible,
  .sdc-confirm-btn:focus-visible,
  .sdc-icon-cancel:focus-visible,
  .sdc-footer-link:focus-visible,
  .sdc-resolve-input:focus-visible,
  .sdc-propose-input:focus-visible,
  .sdc-quote-clear:focus-visible {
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
    gap: 10px;
    padding: 2px 0 4px;
    border-top: none;
    user-select: text;
  }

  .sdc-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sdc-row {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 5px;
    border-top: none;
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .sdc-row.is-open {
    padding: 11px 14px;
    border-radius: 0;
    background: var(--glass-card-bg);
    border: 1px solid var(--border-subtle);
    border-left: 2px solid var(--text-strong);
  }

  .sdc-row.is-open:hover {
    background: var(--glass-card-hover);
    border-color: var(--border-medium);
    border-left-color: var(--text-strong);
  }

  .sdc-row.is-resolved {
    gap: 4px;
    padding: 6px 2px 6px 12px;
    border-radius: 0;
    background: transparent;
    border: none;
    border-left: 2px solid var(--border-medium);
  }

  .sdc-row.is-highlighted {
    background: var(--bg-surface-hover);
    box-shadow: 0 0 0 1px var(--border-medium);
  }

  .sdc-row-main {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .sdc-row-title-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .sdc-status-label {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-muted);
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
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .sdc-row-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .sdc-row.is-resolved .sdc-row-title {
    font-weight: 600;
    color: var(--text-strong);
  }

  .sdc-sec-tag,
  .sdc-impact-tag {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .sdc-row-sub {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .sdc-row-actions {
    display: flex;
    align-items: center;
    gap: 12px;
    padding-top: 2px;
    flex-shrink: 0;
  }

  .sdc-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-strong);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease, opacity 0.14s ease;
  }

  .sdc-btn.is-decide {
    background: var(--bg-surface);
    border-color: var(--border-medium);
    color: var(--text-strong);
    font-weight: 500;
  }

  .sdc-btn.is-decide:hover {
    background: var(--bg-surface-hover);
    opacity: 1;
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

  .sdc-resolve-form {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-top: 6px;
  }

  .sdc-propose-form {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-top: 6px;
  }

  .sdc-propose-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .sdc-quote-chip {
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

  .sdc-quote-bar {
    width: 2px;
    align-self: stretch;
    border-radius: 999px;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .sdc-quote-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .sdc-quote-clear {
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

  .sdc-quote-clear:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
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
    padding-top: 2px;
    border-top: none;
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
