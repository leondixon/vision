<script lang="ts">
  import { FileText, CheckCircle2, Pencil, MessageSquare, Send, X } from 'lucide-svelte';
  import { renderThreadMarkdown, handleMarkdownClickEvent } from '../markdown';
  import { store } from '../stores/app.svelte';
  import type { ThreadWorkflow } from '../types';

  interface Props {
    specMarkdown: string;
    workflow?: ThreadWorkflow | null;
    timestamp?: string;
    settledDecisionCount?: number;
    busy?: boolean;
    onApprove?: (specMarkdown: string) => Promise<unknown> | void;
    onSaveEdit?: (specMarkdown: string) => Promise<unknown> | void;
    onRequestChanges?: (feedback: string) => Promise<unknown> | void;
  }

  let {
    specMarkdown,
    workflow = null,
    timestamp = '',
    settledDecisionCount = 0,
    busy = false,
    onApprove,
    onSaveEdit,
    onRequestChanges
  }: Props = $props();

  let editing = $state(false);
  let draft = $state('');
  let changesOpen = $state(false);
  let feedbackDraft = $state('');

  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const isApproved = $derived(
    Boolean(workflow?.spec_approved_at) ||
      workflow?.stage === 'implementing' ||
      workflow?.stage === 'done'
  );
  const canReview = $derived(!isApproved && workflow?.stage === 'spec_review');
  const effectiveMarkdown = $derived(
    editing ? draft : workflow?.spec_markdown || specMarkdown
  );

  function startEdit() {
    draft = workflow?.spec_markdown || specMarkdown;
    editing = true;
    changesOpen = false;
  }

  async function saveEdit() {
    const next = draft.trim();
    if (!next) return;
    await onSaveEdit?.(next);
    editing = false;
  }

  async function submitApprove() {
    if (busy) return;
    const content = editing ? draft.trim() : effectiveMarkdown;
    editing = false;
    await onApprove?.(content);
  }

  async function submitFeedback(e?: SubmitEvent) {
    e?.preventDefault();
    const trimmed = feedbackDraft.trim();
    if (!trimmed || busy) return;
    await onRequestChanges?.(trimmed);
    feedbackDraft = '';
    changesOpen = false;
  }

  function handleMdClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenUrl: (href, openExternal) => {
        if (openExternal) void store.openExternalUrl(href);
        else store.openUrlInViewer(href);
      }
    });
  }
</script>

<div class="spec-card" class:is-approved={isApproved}>
  <div class="spec-head">
    <div class="spec-head-left">
      {#if isApproved}
        <span class="spec-badge is-approved">
          <CheckCircle2 size={12} />
          <span>Spec Approved</span>
        </span>
      {:else}
        <span class="spec-badge is-review">
          <FileText size={12} />
          <span>Spec Review</span>
        </span>
      {/if}

      {#if workflow?.recommended_team_name}
        <span class="meta-chip">{workflow.recommended_team_name}</span>
      {:else if workflow?.recommended_bot_names && workflow.recommended_bot_names.length > 0}
        <span class="meta-chip">{workflow.recommended_bot_names.join(', ')}</span>
      {/if}

      {#if settledDecisionCount > 0}
        <span class="meta-chip">
          {settledDecisionCount} {settledDecisionCount === 1 ? 'decision' : 'decisions'} settled
        </span>
      {/if}
    </div>

    <div class="spec-head-right">
      {#if canReview && !editing}
        <button type="button" class="edit-spec-btn" onclick={startEdit}>
          <Pencil size={11} />
          <span>Edit</span>
        </button>
      {/if}
      {#if timestamp}
        <span class="spec-time">{timestamp}</span>
      {/if}
    </div>
  </div>

  {#if editing}
    <div class="spec-editor-wrap">
      <textarea
        class="spec-editor selectable"
        rows={10}
        bind:value={draft}
        disabled={busy}
      ></textarea>
      <div class="editor-actions">
        <button
          type="button"
          class="sec-btn"
          onclick={() => (editing = false)}
          disabled={busy}
        >
          Cancel
        </button>
        {#if onSaveEdit}
          <button
            type="button"
            class="sec-btn"
            onclick={saveEdit}
            disabled={busy || !draft.trim()}
          >
            Save Draft
          </button>
        {/if}
      </div>
    </div>
  {:else}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="spec-body md-content selectable" onclick={handleMdClick}>
      {@html renderThreadMarkdown(effectiveMarkdown, knownBotNames)}
    </div>
  {/if}

  {#if canReview}
    <div class="spec-footer">
      {#if changesOpen}
        <form class="changes-form" onsubmit={submitFeedback}>
          <input
            type="text"
            class="changes-input selectable"
            placeholder="Describe changes to request…"
            bind:value={feedbackDraft}
            disabled={busy}
          />
          <button
            type="submit"
            class="sec-btn"
            disabled={busy || !feedbackDraft.trim()}
          >
            <Send size={12} />
            <span>{busy ? 'Sending…' : 'Send'}</span>
          </button>
          <button
            type="button"
            class="icon-cancel-btn"
            onclick={() => (changesOpen = false)}
            aria-label="Cancel feedback"
          >
            <X size={13} />
          </button>
        </form>
      {:else}
        <div class="spec-actions">
          <button
            type="button"
            class="approve-btn"
            disabled={busy}
            onclick={submitApprove}
          >
            <CheckCircle2 size={13} />
            <span>{busy ? 'Starting…' : 'Approve & Implement'}</span>
          </button>
          {#if onRequestChanges}
            <button
              type="button"
              class="sec-btn"
              disabled={busy}
              onclick={() => {
                editing = false;
                changesOpen = true;
              }}
            >
              <MessageSquare size={12} />
              <span>Request Changes</span>
            </button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .spec-card {
    display: flex;
    flex-direction: column;
    gap: 11px;
    padding: 15px 18px;
    border-radius: 18px;
    background: linear-gradient(180deg, rgba(245, 158, 11, 0.055), var(--bg-surface) 38%);
    border: 1px solid rgba(245, 158, 11, 0.34);
    color: var(--text-primary);
  }

  .spec-card.is-approved {
    border-color: rgba(34, 197, 94, 0.3);
    background: linear-gradient(180deg, rgba(34, 197, 94, 0.045), var(--bg-surface) 38%);
  }

  .spec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .spec-head-left,
  .spec-head-right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }

  .spec-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .spec-badge.is-review {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.32);
  }

  .spec-badge.is-approved {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .meta-chip {
    padding: 2px 7px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .edit-spec-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.14s ease, color 0.14s ease;
  }

  .edit-spec-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .spec-time {
    font-size: 11px;
    color: var(--text-muted);
  }

  .spec-body {
    max-height: 420px;
    overflow-y: auto;
    font-size: 13.5px;
    line-height: 1.52;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .spec-editor-wrap {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .spec-editor {
    width: 100%;
    padding: 12px 14px;
    border-radius: 14px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12px;
    line-height: 1.48;
    resize: vertical;
    outline: none;
  }

  .spec-editor:focus {
    border-color: var(--accent-color);
  }

  .editor-actions,
  .spec-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .spec-footer {
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
  }

  .approve-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 15px;
    border-radius: 999px;
    border: 1px solid rgba(34, 197, 94, 0.42);
    background: rgba(34, 197, 94, 0.16);
    color: #22c55e;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: filter 0.14s ease, background-color 0.14s ease;
  }

  .approve-btn:hover:not(:disabled) {
    filter: brightness(1.08);
    background: rgba(34, 197, 94, 0.24);
  }

  .approve-btn:disabled,
  .sec-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .sec-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .sec-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .changes-form {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .changes-input {
    flex: 1;
    min-width: 0;
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .changes-input:focus {
    border-color: var(--accent-color);
  }

  .icon-cancel-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    cursor: pointer;
  }

  .icon-cancel-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }
</style>
