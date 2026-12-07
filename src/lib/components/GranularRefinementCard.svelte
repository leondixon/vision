<script lang="ts">
  import { Check, MessageSquare, ArrowRight, GitCommitHorizontal, X } from 'lucide-svelte';
  import type { ThreadDecision } from '../types';

  interface Props {
    decision: ThreadDecision;
    merging?: boolean;
    onApply: (decision: ThreadDecision, resolution: string) => Promise<unknown> | void;
    onDiscuss: (decision: ThreadDecision) => void;
    onDismiss: (decision: ThreadDecision) => Promise<unknown> | void;
  }

  let {
    decision,
    merging = false,
    onApply,
    onDiscuss,
    onDismiss
  }: Props = $props();

  let draft = $state('');
  let busy = $state(false);

  $effect(() => {
    draft = decision.proposed_change?.trim() || '';
  });

  const layer = $derived(
    decision.refines_layer === 'technical'
      ? 'technical'
      : decision.refines_layer === 'product'
        ? 'product'
        : 'goal'
  );

  const targetName = $derived(
    layer === 'technical'
      ? 'Technical Decisions'
      : layer === 'product'
        ? 'Product Decisions'
        : 'Goal'
  );

  const badgeLabel = $derived(
    layer === 'technical'
      ? 'Refines Technical'
      : layer === 'product'
        ? 'Refines Product'
        : 'Refines Goal'
  );

  async function submitApply(e?: SubmitEvent) {
    e?.preventDefault();
    if (busy || merging) return;
    busy = true;
    try {
      const value = draft.trim() || decision.proposed_change?.trim() || 'Applied';
      await onApply(decision, value);
    } finally {
      busy = false;
    }
  }

  async function handleDismiss() {
    if (busy || merging) return;
    busy = true;
    try {
      await onDismiss(decision);
    } finally {
      busy = false;
    }
  }
</script>

<div
  class="refinement-card is-{layer}"
  class:is-merging={merging}
>
  <div class="rc-head">
    <div class="rc-head-left">
      <span class="rc-badge is-{layer}">
        <GitCommitHorizontal size={11.5} />
        <span>{badgeLabel}</span>
      </span>

      {#if decision.refines_section}
        <span class="rc-section-pill">{decision.refines_section}</span>
      {/if}
    </div>

    {#if merging}
      <span class="rc-merging-status">Merging into {targetName}…</span>
    {/if}
  </div>

  <div class="rc-title selectable">{decision.title}</div>

  {#if decision.proposed_change || decision.summary}
    <p class="rc-delta selectable">{decision.proposed_change || decision.summary}</p>
  {/if}

  <form class="rc-actions" onsubmit={submitApply}>
    <input
      type="text"
      class="rc-input selectable"
      placeholder="Optional note or override…"
      bind:value={draft}
      disabled={busy || merging}
    />
    <button type="submit" class="rc-apply-btn" disabled={busy || merging}>
      <Check size={12} />
      <span>{merging ? 'Merging…' : 'Apply & merge'}</span>
    </button>
    <button
      type="button"
      class="rc-sec-btn"
      disabled={busy || merging}
      onclick={() => onDiscuss(decision)}
    >
      <MessageSquare size={11.5} />
      <span>{decision.message_count > 0 ? `Discuss (${decision.message_count})` : 'Discuss'}</span>
      <ArrowRight size={11} />
    </button>
    <button
      type="button"
      class="rc-dismiss-btn"
      title="Dismiss refinement"
      aria-label="Dismiss refinement"
      disabled={busy || merging}
      onclick={handleDismiss}
    >
      <X size={12} />
    </button>
  </form>
</div>

<style>
  .refinement-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 15px 18px;
    border-radius: 18px;
    color: var(--text-primary);
    transition:
      transform 0.26s cubic-bezier(0.22, 1, 0.36, 1),
      opacity 0.24s ease,
      border-color 0.2s ease;
  }

  .refinement-card.is-goal {
    background: linear-gradient(180deg, var(--accent-soft), var(--bg-surface) 38%);
    border: 1px dashed var(--accent-border);
  }

  .refinement-card.is-product {
    background: linear-gradient(180deg, rgba(245, 158, 11, 0.09), var(--bg-surface) 38%);
    border: 1px dashed rgba(245, 158, 11, 0.38);
  }

  .refinement-card.is-technical {
    background: linear-gradient(180deg, rgba(139, 92, 246, 0.1), var(--bg-surface) 38%);
    border: 1px dashed rgba(139, 92, 246, 0.38);
  }

  .refinement-card.is-merging {
    transform: translateY(-10px) scale(0.97);
    opacity: 0.25;
    pointer-events: none;
  }

  .rc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .rc-head-left {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .rc-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .rc-badge.is-goal {
    color: var(--accent-color);
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
  }

  .rc-badge.is-product {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.12);
    border: 1px solid rgba(245, 158, 11, 0.3);
  }

  .rc-badge.is-technical {
    color: #a78bfa;
    background: rgba(139, 92, 246, 0.14);
    border: 1px solid rgba(139, 92, 246, 0.32);
  }

  :global(:root[data-theme='light']) .rc-badge.is-technical {
    color: #6d28d9;
  }

  .rc-section-pill {
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .rc-merging-status {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .rc-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.4;
  }

  .rc-delta {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.48;
    color: var(--text-secondary);
  }

  .rc-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    padding-top: 4px;
  }

  .rc-input {
    flex: 1;
    min-width: 150px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .rc-input:focus {
    border-color: var(--border-medium);
  }

  .rc-apply-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .rc-apply-btn:hover:not(:disabled) {
    opacity: 0.88;
  }

  .rc-sec-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .rc-sec-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .rc-dismiss-btn {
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

  .rc-dismiss-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .rc-apply-btn:disabled,
  .rc-sec-btn:disabled,
  .rc-dismiss-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
