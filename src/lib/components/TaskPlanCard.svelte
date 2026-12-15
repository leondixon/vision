<script module lang="ts">
  export interface PlanStepComment {
    step: string;
    comment: string;
  }
</script>

<script lang="ts">
  import { tick } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import { fly } from 'svelte/transition';
  import { Circle, MessageSquare, MinusCircle, XCircle } from 'lucide-svelte';
  import { ms } from '../motion';
  import type { PlanEntry } from '../types';

  interface Props {
    entries: PlanEntry[];
    live?: boolean;
    /** Proposed plan awaiting the user: enables per-step comments and the Proceed footer. */
    canProceed?: boolean;
    onProceed?: (comments: PlanStepComment[]) => void;
  }

  let { entries, live = false, canProceed = false, onProceed }: Props = $props();

  const uid = $props.id();

  function normalizeStatus(raw: string): 'completed' | 'in_progress' | 'failed' | 'skipped' | 'pending' {
    const s = (raw || '').toLowerCase();
    if (s === 'completed' || s === 'complete' || s === 'done' || s === 'ok') return 'completed';
    if (s === 'in_progress' || s === 'in-progress' || s === 'running' || s === 'active') {
      return 'in_progress';
    }
    if (s === 'failed' || s === 'error') return 'failed';
    if (s === 'skipped' || s === 'cancelled' || s === 'canceled') return 'skipped';
    return 'pending';
  }

  function statusLabel(status: ReturnType<typeof normalizeStatus>): string {
    switch (status) {
      case 'completed':
        return 'Completed';
      case 'in_progress':
        return 'In progress';
      case 'failed':
        return 'Failed';
      case 'skipped':
        return 'Skipped';
      default:
        return 'Pending';
    }
  }

  const statuses = $derived(entries.map((e) => normalizeStatus(e.status)));
  const doneCount = $derived(statuses.filter((s) => s === 'completed' || s === 'skipped').length);
  const failedCount = $derived(statuses.filter((s) => s === 'failed').length);
  const interactive = $derived(canProceed && Boolean(onProceed));

  // Announce only progress transitions; re-reading the whole plan on every update spams screen readers.
  let announcement = $state('');
  let lastDone: number | null = null;
  let lastFailed: number | null = null;
  $effect(() => {
    const done = doneCount;
    const failed = failedCount;
    const total = entries.length;
    if (!live || lastDone === null || lastFailed === null) {
      lastDone = done;
      lastFailed = failed;
      return;
    }
    if (failed > lastFailed) {
      announcement = `Step failed (${failed} failed of ${total})`;
    } else if (done > lastDone) {
      announcement = done >= total ? 'Plan complete' : `Step ${done} of ${total} complete`;
    }
    lastDone = done;
    lastFailed = failed;
  });

  // Keyed by position + text so a re-planned step doesn't inherit a comment written for another.
  function stepKey(entry: PlanEntry, idx: number): string {
    return `${idx}:${entry.content}`;
  }

  let comments = $state<Record<string, string>>({});
  let editingKey = $state<string | null>(null);
  let draft = $state('');

  const stepComments = $derived(
    entries
      .map((entry, idx) => ({ step: entry.content, comment: comments[stepKey(entry, idx)]?.trim() ?? '' }))
      .filter((c) => c.comment.length > 0)
  );

  function commentButtonId(idx: number): string {
    return `${uid}-comment-btn-${idx}`;
  }

  function commentInputId(idx: number): string {
    return `${uid}-comment-input-${idx}`;
  }

  async function startEditing(key: string, idx: number) {
    if (editingKey === key) {
      cancelEditing(idx);
      return;
    }
    editingKey = key;
    draft = comments[key] ?? '';
    await tick();
    document.getElementById(commentInputId(idx))?.focus();
  }

  function restoreFocus(idx: number) {
    void tick().then(() => document.getElementById(commentButtonId(idx))?.focus());
  }

  function saveComment(key: string, idx: number) {
    const text = draft.trim();
    const next = { ...comments };
    if (text) next[key] = text;
    else delete next[key];
    comments = next;
    editingKey = null;
    draft = '';
    restoreFocus(idx);
  }

  function cancelEditing(idx: number) {
    editingKey = null;
    draft = '';
    restoreFocus(idx);
  }

  function handleCommentKeydown(e: KeyboardEvent, key: string, idx: number) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      cancelEditing(idx);
    } else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      saveComment(key, idx);
    }
  }

  function proceed() {
    // An open editor counts as intent: commit its draft rather than silently dropping it.
    if (editingKey !== null) {
      const text = draft.trim();
      const next = { ...comments };
      if (text) next[editingKey] = text;
      else delete next[editingKey];
      comments = next;
      editingKey = null;
      draft = '';
    }
    onProceed?.(stepComments);
  }
</script>

<span class="sr-only" aria-live="polite" aria-atomic="true">{announcement}</span>

{#if entries.length > 0}
  <div
    class="plan-status"
    class:interactive
    role="group"
    aria-label={interactive
      ? `Proposed plan, ${entries.length} ${entries.length === 1 ? 'step' : 'steps'}`
      : `Task breakdown, ${doneCount} of ${entries.length} done`}
  >
    <ol class="plan-list" class:settled={!live}>
      {#each entries as entry, idx (idx)}
        {@const st = normalizeStatus(entry.status)}
        {@const key = stepKey(entry, idx)}
        {@const comment = comments[key]}
        {@const editing = editingKey === key}
        <li class={`plan-item is-${st}`} in:fly={{ y: -4, duration: ms(180), easing: cubicOut }}>
          <div class="plan-row">
            <span class="plan-icon" aria-hidden="true">
              {#if st === 'completed'}
                <svg class="plan-done" viewBox="0 0 16 16" width="13" height="13">
                  <circle cx="8" cy="8" r="8" />
                  <path d="M4.6 8.3l2.2 2.2 4.6-4.8" />
                </svg>
              {:else if st === 'in_progress'}
                <span class="plan-spinner"></span>
              {:else if st === 'failed'}
                <XCircle size={13} />
              {:else if st === 'skipped'}
                <MinusCircle size={13} />
              {:else}
                <Circle size={13} />
              {/if}
            </span>
            <span class="plan-text">
              <span class="sr-only">{statusLabel(st)}:</span>
              <span class="plan-content selectable">{entry.content}</span>
            </span>
            {#if entry.priority === 'high'}
              <span class="plan-priority" title="High priority">high</span>
            {/if}
            {#if interactive}
              <button
                type="button"
                id={commentButtonId(idx)}
                class="plan-comment-btn"
                class:has-comment={Boolean(comment)}
                aria-expanded={editing}
                aria-controls={editing ? `${uid}-comment-form-${idx}` : undefined}
                aria-label={comment
                  ? `Edit comment on step ${idx + 1}: ${entry.content}`
                  : `Comment on step ${idx + 1}: ${entry.content}`}
                title={comment ? 'Edit comment' : 'Comment on this step'}
                onclick={() => void startEditing(key, idx)}
              >
                <MessageSquare size={12} aria-hidden="true" />
              </button>
            {/if}
          </div>

          {#if editing}
            <form
              id={`${uid}-comment-form-${idx}`}
              class="plan-comment-form"
              onsubmit={(e) => {
                e.preventDefault();
                saveComment(key, idx);
              }}
            >
              <label class="sr-only" for={commentInputId(idx)}>
                Comment on step {idx + 1}
              </label>
              <textarea
                id={commentInputId(idx)}
                class="plan-comment-input"
                rows="2"
                placeholder="Add a note for this step…"
                bind:value={draft}
                onkeydown={(e) => handleCommentKeydown(e, key, idx)}
              ></textarea>
              <div class="plan-comment-actions">
                <button type="button" class="plan-btn quiet" onclick={() => cancelEditing(idx)}>
                  Cancel
                </button>
                <button type="submit" class="plan-btn">Save</button>
              </div>
            </form>
          {:else if comment}
            <p class="plan-note">
              <span class="sr-only">Your comment:</span>
              {comment}
            </p>
          {/if}
        </li>
      {/each}
    </ol>

    {#if interactive}
      <div class="plan-footer">
        <span class="plan-footer-hint">
          {stepComments.length > 0
            ? `${stepComments.length} ${stepComments.length === 1 ? 'comment' : 'comments'} will be sent with the plan`
            : 'Comment on any step, or proceed as planned'}
        </span>
        <button type="button" class="plan-btn primary" onclick={proceed}>
          {stepComments.length > 0
            ? `Proceed with ${stepComments.length} ${stepComments.length === 1 ? 'comment' : 'comments'}`
            : 'Proceed'}
        </button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .plan-status {
    padding: 4px 0 2px;
    font-size: 12.5px;
    min-width: 0;
    max-width: 100%;
  }

  .plan-status.interactive {
    padding: 10px 12px;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-elevated);
  }

  .plan-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .plan-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
    line-height: 1.4;
    color: var(--text-primary);
  }

  .plan-row {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    min-width: 0;
  }

  .plan-icon {
    flex-shrink: 0;
    margin-top: 2px;
    width: 13px;
    height: 13px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
  }

  .plan-done {
    display: block;
  }

  .plan-done circle {
    fill: var(--success);
  }

  .plan-done path {
    fill: none;
    stroke: #fff;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .plan-spinner {
    box-sizing: border-box;
    width: 13px;
    height: 13px;
    border-radius: 50%;
    border: 1.5px solid var(--border-medium);
    border-top-color: var(--spark, var(--accent-color));
    animation: plan-spin var(--dur-spin, 1s) linear infinite;
  }

  @keyframes plan-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .plan-text {
    flex: 1;
    min-width: 0;
  }

  .plan-content {
    position: relative;
    word-break: break-word;
    overflow-wrap: anywhere;
  }

  /* Drawn strike-through: completion reads as the line sweeping across, not a sudden restyle. */
  .plan-content::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    top: 0.62em;
    height: 1px;
    background: currentColor;
    transform: scaleX(0);
    transform-origin: left center;
    transition: transform var(--dur-base, 180ms) var(--ease-out);
    pointer-events: none;
  }

  .settled .plan-content::after {
    transition: none;
  }

  .plan-item.is-completed .plan-content {
    color: var(--text-muted);
  }

  .plan-item.is-completed .plan-content::after {
    transform: scaleX(1);
  }

  .plan-item.is-in_progress .plan-content {
    color: var(--text-strong);
    font-weight: 600;
  }

  .plan-item.is-failed .plan-icon {
    color: var(--danger);
  }

  .plan-item.is-failed .plan-content {
    color: var(--danger);
  }

  .plan-item.is-skipped .plan-content {
    color: var(--text-muted);
    text-decoration: line-through;
  }

  .plan-priority {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-text);
    margin-top: 1px;
  }

  .plan-comment-btn {
    flex-shrink: 0;
    width: 22px;
    height: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 5px;
    color: var(--text-muted);
    opacity: 0.55;
    transition:
      opacity var(--dur-fast, 100ms) ease,
      background var(--dur-fast, 100ms) ease;
  }

  .plan-item:hover .plan-comment-btn,
  .plan-comment-btn:focus-visible,
  .plan-comment-btn[aria-expanded='true'],
  .plan-comment-btn.has-comment {
    opacity: 1;
  }

  .plan-comment-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .plan-comment-btn.has-comment {
    color: var(--accent-text);
  }

  .plan-comment-form {
    margin-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .plan-comment-input {
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    min-height: 44px;
    padding: 6px 8px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
  }

  .plan-comment-input:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 0;
  }

  .plan-comment-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .plan-note {
    margin: 0 0 0 20px;
    padding: 4px 8px;
    border-left: 2px solid var(--accent-color);
    border-radius: 0 6px 6px 0;
    background: var(--accent-soft);
    color: var(--text-primary);
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .plan-footer {
    margin-top: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .plan-footer-hint {
    min-width: 0;
    font-size: 12px;
    color: var(--text-muted);
  }

  .plan-btn {
    flex-shrink: 0;
    padding: 4px 10px;
    border-radius: 6px;
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
  }

  .plan-btn:hover {
    background: var(--bg-surface-hover);
  }

  .plan-btn.quiet {
    background: transparent;
    border-color: transparent;
    color: var(--text-secondary);
  }

  .plan-btn.primary {
    background: var(--accent-color);
    border-color: var(--accent-color);
    color: var(--text-on-accent);
  }

  .plan-btn.primary:hover {
    filter: brightness(1.08);
  }

  .plan-btn:focus-visible,
  .plan-comment-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  @media (prefers-reduced-motion: reduce) {
    .plan-spinner {
      animation: none;
    }

    .plan-content::after,
    .plan-comment-btn {
      transition: none;
    }
  }
</style>
