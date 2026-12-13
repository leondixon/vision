<script lang="ts">
  import { ShieldCheck, Check, X, Save, Hash, Ticket } from 'lucide-svelte';
  import { store } from '../stores/app.svelte';
  import type { ApprovalRequestRecord } from '../types';

  interface Props {
    approval: ApprovalRequestRecord;
    compact?: boolean;
  }

  let { approval, compact = false }: Props = $props();

  let busy = $state(false);
  let reason = $state('');

  // Editable copies of known payload fields
  let slackText = $state('');
  let linearBody = $state('');
  let linearStatus = $state('');
  let linearPriority = $state('');
  let linearTitle = $state('');

  $effect(() => {
    const p = approval.payload ?? {};
    slackText = typeof p.text === 'string' ? p.text : '';
    linearBody = typeof p.body === 'string' ? p.body : '';
    linearStatus =
      typeof p.status === 'string'
        ? p.status
        : typeof p.state === 'string'
          ? p.state
          : '';
    linearPriority =
      p.priority !== undefined && p.priority !== null ? String(p.priority) : '';
    linearTitle = typeof p.title === 'string' ? p.title : '';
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

  const isEdited = $derived.by(() => {
    const p = approval.payload ?? {};
    if (isSlackPost && slackText !== (typeof p.text === 'string' ? p.text : '')) return true;
    if (isLinearComment && linearBody !== (typeof p.body === 'string' ? p.body : '')) return true;
    if (isLinearUpdate) {
      const origStatus =
        typeof p.status === 'string' ? p.status : typeof p.state === 'string' ? p.state : '';
      const origPriority =
        p.priority !== undefined && p.priority !== null ? String(p.priority) : '';
      const origTitle = typeof p.title === 'string' ? p.title : '';
      if (linearStatus !== origStatus || linearPriority !== origPriority || linearTitle !== origTitle) {
        return true;
      }
    }
    return false;
  });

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

  async function reject() {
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
</script>

<section
  class="appr-card"
  class:compact
  aria-label={`Approval request: ${approval.summary}`}
>
  <div class="appr-header">
    <div class="appr-title-wrap">
      <ShieldCheck size={15} class="appr-icon" />
      <span class="appr-heading">Approval required</span>
      <span class="appr-source" class:slack={approval.source === 'slack'} class:linear={approval.source === 'linear'}>
        {#if approval.source === 'slack'}
          <Hash size={11} /> Slack
        {:else}
          <Ticket size={11} /> Linear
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
      <div class="appr-field">
        <label for={`appr-slack-text-${approval.id}`}>Message text</label>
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
      <div class="appr-field">
        <label for={`appr-linear-body-${approval.id}`}>Comment body</label>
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
        <div class="appr-field">
          <label for={`appr-linear-status-${approval.id}`}>Status</label>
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

        <div class="appr-field">
          <label for={`appr-linear-priority-${approval.id}`}>Priority</label>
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
        <div class="appr-field">
          <label for={`appr-linear-title-${approval.id}`}>Title</label>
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

    <div class="appr-field">
      <label for={`appr-reason-${approval.id}`}>Rejection reason (optional)</label>
      <input
        id={`appr-reason-${approval.id}`}
        type="text"
        placeholder="Explain why if rejecting…"
        bind:value={reason}
        disabled={busy}
      />
    </div>
  </div>

  <div class="appr-actions" role="group" aria-label="Approval actions">
    <button
      type="button"
      class="appr-btn approve"
      disabled={busy}
      onclick={() => void approve(false)}
    >
      <Check size={13} />
      <span>Approve</span>
    </button>

    <button
      type="button"
      class="appr-btn save-approve"
      disabled={busy || !isEdited}
      onclick={() => void approve(true)}
      title={isEdited ? 'Approve with your edited fields' : 'Edit fields above to enable Save & Approve'}
    >
      <Save size={13} />
      <span>Save &amp; Approve</span>
    </button>

    <button
      type="button"
      class="appr-btn reject"
      disabled={busy}
      onclick={() => void reject()}
    >
      <X size={13} />
      <span>Reject</span>
    </button>
  </div>
</section>

<style>
  .appr-card {
    margin: 8px 0;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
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
    color: var(--accent-color);
    flex-shrink: 0;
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
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .appr-source.slack {
    background: rgba(16, 185, 129, 0.14);
    color: #10b981;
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
    gap: 6px;
  }

  .appr-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 11px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    border: 1px solid var(--border-medium);
    background: var(--bg-elevated);
    color: var(--text-primary);
    transition: background 0.12s ease, opacity 0.12s ease;
  }

  .appr-btn.approve {
    background: var(--accent-color);
    border-color: transparent;
    color: #ffffff;
  }

  .appr-btn.approve:hover:not(:disabled) {
    background: var(--accent-hover);
  }

  .appr-btn.save-approve {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.35);
    color: #22c55e;
  }

  .appr-btn.save-approve:hover:not(:disabled) {
    background: rgba(34, 197, 94, 0.22);
  }

  .appr-btn.reject {
    background: rgba(229, 72, 77, 0.12);
    border-color: rgba(229, 72, 77, 0.32);
    color: var(--danger);
  }

  .appr-btn.reject:hover:not(:disabled) {
    background: rgba(229, 72, 77, 0.2);
  }

  .appr-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
</style>
