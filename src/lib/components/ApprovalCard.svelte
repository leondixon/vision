<script lang="ts">
  import { ShieldCheck, Check, X, Hash, Ticket, RotateCcw } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import { store } from '../stores/app.svelte';
  import type { ApprovalRequestRecord } from '../types';

  interface Props {
    approval: ApprovalRequestRecord;
    compact?: boolean;
  }

  let { approval, compact = false }: Props = $props();

  let busy = $state(false);
  let reason = $state('');
  let rejecting = $state(false);
  let reasonInputEl = $state<HTMLInputElement | null>(null);
  let rejectTriggerEl = $state<HTMLButtonElement | null>(null);

  // Editable copies of known payload fields
  let slackText = $state('');
  let linearBody = $state('');
  let linearStatus = $state('');
  let linearPriority = $state('');
  let linearTitle = $state('');

  const original = $derived.by(() => {
    const p = approval.payload ?? {};
    return {
      text: typeof p.text === 'string' ? p.text : '',
      body: typeof p.body === 'string' ? p.body : '',
      status:
        typeof p.status === 'string' ? p.status : typeof p.state === 'string' ? p.state : '',
      priority: p.priority !== undefined && p.priority !== null ? String(p.priority) : '',
      title: typeof p.title === 'string' ? p.title : ''
    };
  });

  // pendingApprovals refreshes (WS reconnect, other approvals arriving) hand us a new object for
  // the same request; only hydrate drafts for a new id so in-progress edits survive.
  let hydratedId: string | null = null;
  $effect(() => {
    const id = approval.id;
    const next = original;
    if (id === hydratedId) return;
    hydratedId = id;
    untrack(() => {
      slackText = next.text;
      linearBody = next.body;
      linearStatus = next.status;
      linearPriority = next.priority;
      linearTitle = next.title;
      rejecting = false;
      reason = '';
    });
  });

  const isSlackPost = $derived(
    approval.source === 'slack' ||
      approval.action.includes('slack') ||
      typeof approval.payload?.text === 'string'
  );

  const isLinearComment = $derived(
    approval.source === 'linear' &&
      (approval.action.includes('comment') || typeof approval.payload?.body === 'string')
  );

  const isLinearUpdate = $derived(
    approval.source === 'linear' &&
      (approval.action.includes('update') ||
        approval.payload?.status !== undefined ||
        approval.payload?.state !== undefined ||
        approval.payload?.priority !== undefined)
  );

  const slackEdited = $derived(isSlackPost && slackText !== original.text);
  const bodyEdited = $derived(isLinearComment && linearBody !== original.body);
  const statusEdited = $derived(isLinearUpdate && linearStatus !== original.status);
  const priorityEdited = $derived(isLinearUpdate && linearPriority !== original.priority);
  const titleEdited = $derived(isLinearUpdate && linearTitle !== original.title);

  const editedCount = $derived(
    [slackEdited, bodyEdited, statusEdited, priorityEdited, titleEdited].filter(Boolean).length
  );
  const isEdited = $derived(editedCount > 0);
  const editHintId = $derived(`appr-edit-hint-${approval.id}`);

  function buildEditedPayload(): Record<string, any> {
    const next: Record<string, any> = { ...(approval.payload ?? {}) };
    if (isSlackPost) {
      next.text = slackText;
    }
    if (isLinearComment) {
      next.body = linearBody;
    }
    if (isLinearUpdate) {
      if (linearStatus.trim() !== '') {
        if ('state' in next && !('status' in next)) {
          next.state = linearStatus.trim();
        } else {
          next.status = linearStatus.trim();
        }
      }
      if (linearPriority.trim() !== '') {
        const asNum = Number(linearPriority);
        next.priority =
          typeof approval.payload?.priority === 'number' && !Number.isNaN(asNum)
            ? asNum
            : linearPriority.trim();
      }
      if (linearTitle.trim() !== '' && 'title' in next) {
        next.title = linearTitle.trim();
      }
    }
    return next;
  }

  async function approve(withEdits: boolean) {
    if (busy) return;
    busy = true;
    try {
      await store.respondApproval(
        approval.id,
        'approve',
        withEdits ? buildEditedPayload() : undefined
      );
    } finally {
      busy = false;
    }
  }

  async function startReject() {
    rejecting = true;
    await tick();
    reasonInputEl?.focus();
  }

  async function cancelReject() {
    rejecting = false;
    reason = '';
    await tick();
    rejectTriggerEl?.focus();
  }

  async function confirmReject() {
    if (busy) return;
    busy = true;
    try {
      await store.respondApproval(
        approval.id,
        'reject',
        undefined,
        reason.trim() || undefined
      );
    } finally {
      busy = false;
    }
  }

  // Mirrors PermissionCard: Enter approves, Escape starts a reject, but never while typing in a field.
  function handleCardKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || rejecting || approval.status !== 'pending') return;
    const target = e.target as HTMLElement | null;
    if (e.key === 'Escape') {
      if (target?.closest('input, textarea, select')) return;
      e.preventDefault();
      e.stopPropagation();
      void startReject();
      return;
    }
    // Buttons already activate on Enter natively; only map Enter on non-interactive focus.
    if (e.key === 'Enter' && !target?.closest('button, a, input, textarea, select, summary')) {
      e.preventDefault();
      void approve(isEdited);
    }
  }

  function handleReasonKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      void cancelReject();
    } else if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault();
      void confirmReject();
    }
  }
</script>

{#snippet editedChip(fieldLabel: string, revert: () => void)}
  <span class="edited-chip">
    <span>Edited</span>
    <span aria-hidden="true">·</span>
    <button
      type="button"
      class="chip-revert"
      onclick={revert}
      disabled={busy}
      aria-label={`Revert ${fieldLabel} to the agent's original`}
    >
      <RotateCcw size={10} aria-hidden="true" />
      Revert
    </button>
  </span>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section
  class="appr-card"
  class:compact
  class:pending={approval.status === 'pending'}
  data-pending-card={compact ? undefined : approval.id}
  aria-label={`Approval request: ${approval.summary}`}
  onkeydown={handleCardKeydown}
>
  <div class="appr-header">
    <div class="appr-title-wrap">
      {#if approval.status === 'pending'}
        <span class="pending-dot" aria-hidden="true"></span>
      {/if}
      <ShieldCheck size={15} class="appr-icon" aria-hidden="true" />
      <span class="appr-heading">Approval required</span>
      <span class="appr-source">
        {#if approval.source === 'slack'}
          <Hash size={11} aria-hidden="true" /> Slack
        {:else}
          <Ticket size={11} aria-hidden="true" /> Linear
        {/if}
      </span>
      <span class="appr-action">{approval.action}</span>
    </div>
  </div>

  <p class="appr-summary selectable">{approval.summary}</p>

  <div class="appr-fields">
    {#if isSlackPost}
      {#if approval.payload?.channel}
        <div class="appr-meta-line">
          <span class="meta-k">Channel:</span>
          <span class="meta-v">#{approval.payload.channel}</span>
          {#if approval.payload?.thread_ts}
            <span class="meta-k">Thread:</span>
            <span class="meta-v">{approval.payload.thread_ts}</span>
          {/if}
        </div>
      {/if}
      <div class="appr-field" class:edited={slackEdited}>
        <div class="appr-label-row">
          <label for={`appr-slack-text-${approval.id}`}>Message text</label>
          {#if slackEdited}{@render editedChip('message text', () => (slackText = original.text))}{/if}
        </div>
        <textarea
          id={`appr-slack-text-${approval.id}`}
          rows={compact ? 2 : 3}
          bind:value={slackText}
          disabled={busy}
        ></textarea>
      </div>
    {/if}

    {#if isLinearComment}
      {#if approval.payload?.issue_id || approval.payload?.id}
        <div class="appr-meta-line">
          <span class="meta-k">Issue:</span>
          <span class="meta-v">{approval.payload.issue_id || approval.payload.id}</span>
        </div>
      {/if}
      <div class="appr-field" class:edited={bodyEdited}>
        <div class="appr-label-row">
          <label for={`appr-linear-body-${approval.id}`}>Comment body</label>
          {#if bodyEdited}{@render editedChip('comment body', () => (linearBody = original.body))}{/if}
        </div>
        <textarea
          id={`appr-linear-body-${approval.id}`}
          rows={compact ? 2 : 3}
          bind:value={linearBody}
          disabled={busy}
        ></textarea>
      </div>
    {/if}

    {#if isLinearUpdate}
      {#if approval.payload?.issue_id || approval.payload?.id}
        <div class="appr-meta-line">
          <span class="meta-k">Issue:</span>
          <span class="meta-v">{approval.payload.issue_id || approval.payload.id}</span>
        </div>
      {/if}
      <div class="appr-inline-grid">
        <div class="appr-field" class:edited={statusEdited}>
          <div class="appr-label-row">
            <label for={`appr-linear-status-${approval.id}`}>Status</label>
            {#if statusEdited}{@render editedChip('status', () => (linearStatus = original.status))}{/if}
          </div>
          <select
            id={`appr-linear-status-${approval.id}`}
            bind:value={linearStatus}
            disabled={busy}
          >
            <option value="">(unchanged)</option>
            <option value="Backlog">Backlog</option>
            <option value="Todo">Todo</option>
            <option value="In Progress">In Progress</option>
            <option value="In Review">In Review</option>
            <option value="Done">Done</option>
            <option value="Canceled">Canceled</option>
            {#if linearStatus && !['Backlog', 'Todo', 'In Progress', 'In Review', 'Done', 'Canceled'].includes(linearStatus)}
              <option value={linearStatus}>{linearStatus}</option>
            {/if}
          </select>
        </div>

        <div class="appr-field" class:edited={priorityEdited}>
          <div class="appr-label-row">
            <label for={`appr-linear-priority-${approval.id}`}>Priority</label>
            {#if priorityEdited}{@render editedChip('priority', () => (linearPriority = original.priority))}{/if}
          </div>
          <select
            id={`appr-linear-priority-${approval.id}`}
            bind:value={linearPriority}
            disabled={busy}
          >
            <option value="">(unchanged)</option>
            <option value="Urgent">Urgent</option>
            <option value="High">High</option>
            <option value="Medium">Medium</option>
            <option value="Low">Low</option>
            <option value="None">None</option>
            {#if linearPriority && !['Urgent', 'High', 'Medium', 'Low', 'None'].includes(linearPriority)}
              <option value={linearPriority}>{linearPriority}</option>
            {/if}
          </select>
        </div>
      </div>

      {#if approval.payload?.title !== undefined}
        <div class="appr-field" class:edited={titleEdited}>
          <div class="appr-label-row">
            <label for={`appr-linear-title-${approval.id}`}>Title</label>
            {#if titleEdited}{@render editedChip('title', () => (linearTitle = original.title))}{/if}
          </div>
          <input
            id={`appr-linear-title-${approval.id}`}
            type="text"
            bind:value={linearTitle}
            disabled={busy}
          />
        </div>
      {/if}
    {/if}

    <details class="appr-raw">
      <summary>Payload JSON</summary>
      <pre class="selectable">{JSON.stringify(approval.payload ?? {}, null, 2)}</pre>
    </details>

    {#if rejecting}
      <div class="appr-field">
        <label for={`appr-reason-${approval.id}`}>Rejection reason (optional)</label>
        <input
          bind:this={reasonInputEl}
          id={`appr-reason-${approval.id}`}
          type="text"
          placeholder="Tell the agent why… (⏎ confirm · Esc cancel)"
          bind:value={reason}
          disabled={busy}
          onkeydown={handleReasonKeydown}
        />
      </div>
    {/if}
  </div>

  <div class="appr-actions" role="group" aria-label="Approval actions">
    {#if rejecting}
      <button
        type="button"
        class="btn btn-danger"
        disabled={busy}
        onclick={() => void confirmReject()}
      >
        <X size={13} aria-hidden="true" />
        <span>Confirm reject</span>
      </button>
      <button
        type="button"
        class="btn btn-ghost"
        disabled={busy}
        onclick={() => void cancelReject()}
      >
        Cancel
      </button>
    {:else}
      <button
        type="button"
        class="btn btn-primary appr-btn"
        data-pending-primary
        disabled={busy}
        aria-describedby={editHintId}
        aria-keyshortcuts="Enter"
        onclick={() => void approve(isEdited)}
      >
        <Check size={13} aria-hidden="true" />
        <span>{isEdited ? 'Approve edited · once' : 'Approve once'}</span>
        <kbd class="appr-kbd" aria-hidden="true">⏎</kbd>
      </button>

      <button
        bind:this={rejectTriggerEl}
        type="button"
        class="btn btn-secondary appr-btn appr-reject-trigger"
        disabled={busy}
        aria-keyshortcuts="Escape"
        onclick={() => void startReject()}
      >
        <X size={13} aria-hidden="true" />
        <span>Reject…</span>
        <kbd class="appr-kbd" aria-hidden="true">⎋</kbd>
      </button>
    {/if}
    <span id={editHintId} class="appr-edit-hint" aria-live="polite">
      {#if isEdited}
        {editedCount} {editedCount === 1 ? 'field' : 'fields'} edited — your changes will be sent
      {:else if !rejecting}
        Runs this one action. Nothing is saved for next time.
      {/if}
    </span>
  </div>
</section>

<style>
  .appr-card {
    margin: 8px 0;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .appr-card.compact {
    margin: 0;
    padding: 10px 12px;
    gap: 8px;
  }

  .appr-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .appr-title-wrap {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .appr-title-wrap :global(.appr-icon) {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .appr-card.pending .appr-title-wrap :global(.appr-icon) {
    color: var(--warning);
  }

  .appr-heading {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .appr-source {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .appr-action {
    font-size: 10.5px;
    font-family: var(--font-mono);
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
  }

  .appr-summary {
    margin: 0;
    font-size: 13px;
    color: var(--text-primary);
    line-height: 1.45;
  }

  .appr-fields {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .appr-meta-line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: 11.5px;
  }

  .meta-k {
    color: var(--text-muted);
  }

  .meta-v {
    font-family: var(--font-mono);
    color: var(--text-primary);
    background: var(--bg-surface-hover);
    padding: 1px 6px;
    border-radius: 5px;
  }

  .appr-inline-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .appr-field {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .appr-field label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
  }

  .appr-field input,
  .appr-field textarea,
  .appr-field select {
    width: 100%;
    padding: 6px 9px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12.5px;
    font-family: inherit;
    resize: vertical;
  }

  .appr-raw {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .appr-raw summary {
    cursor: pointer;
    user-select: none;
  }

  .appr-raw pre {
    margin: 6px 0 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    overflow-x: auto;
    max-height: 160px;
    color: var(--text-primary);
  }

  .appr-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  /* Quiet at rest so it never competes with Approve once; destructive intent shows on hover. */
  .appr-reject-trigger {
    color: var(--text-secondary);
  }

  .appr-reject-trigger:hover:not(:disabled) {
    background: var(--danger-soft);
    border-color: var(--danger-border);
    color: var(--danger);
  }

  .appr-kbd {
    font-family: inherit;
    font-size: 11px;
    opacity: 0.7;
  }

  .appr-edit-hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .appr-label-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 18px;
  }

  .appr-field.edited textarea,
  .appr-field.edited input,
  .appr-field.edited select {
    border-color: var(--accent-border);
  }

  .edited-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0 2px 0 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 10.5px;
    font-weight: 500;
    line-height: 18px;
  }

  .chip-revert {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 0 6px;
    border: none;
    border-radius: 999px;
    background: transparent;
    color: inherit;
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .chip-revert:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .appr-card.pending {
    border-color: var(--warning-border);
  }

  .appr-card.pending:not(.compact) {
    border-left: 3px solid var(--warning);
    padding-left: 12px;
  }

  /* Ring pulse runs on a composited ::after (transform + opacity) instead of repainting box-shadow. */
  .pending-dot {
    position: relative;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warning);
    flex-shrink: 0;
  }

  .pending-dot::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background: var(--warning);
    opacity: 0;
    will-change: transform, opacity;
    animation: appr-ring 1.6s var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)) infinite;
  }

  @keyframes appr-ring {
    0% {
      transform: scale(1);
      opacity: 0.55;
    }
    100% {
      transform: scale(2.3);
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pending-dot::after {
      animation: none;
    }
  }
</style>
