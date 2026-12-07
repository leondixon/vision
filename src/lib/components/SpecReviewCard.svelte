<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { CheckCircle2, Pencil, MessageSquare, Send, X } from 'lucide-svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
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
  let quotedExcerpt = $state('');
  let specBodyEl: HTMLDivElement | undefined = $state();
  let feedbackInputEl: HTMLInputElement | undefined = $state();

  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const feedbackDraftKey = $derived(`spec-feedback:${store.activeThreadId ?? 't'}`);
  let loadedFeedbackKey: string | null = null;
  $effect(() => {
    const key = feedbackDraftKey;
    if (key !== loadedFeedbackKey) {
      loadedFeedbackKey = key;
      feedbackDraft = untrack(() => store.getDraft(key));
    }
  });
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

  async function handleSelectionComment(selectedText: string) {
    if (!canReview || !onRequestChanges || editing) return;
    quotedExcerpt = selectedText.replace(/\s+/g, ' ').trim();
    changesOpen = true;
    await tick();
    feedbackInputEl?.focus();
  }

  function closeFeedbackForm() {
    changesOpen = false;
    quotedExcerpt = '';
  }

  async function submitFeedback(e?: SubmitEvent) {
    e?.preventDefault();
    const trimmed = feedbackDraft.trim();
    if (!trimmed || busy) return;
    const quote = quotedExcerpt.trim();
    const formattedQuote =
      quote.length > 220 ? `${quote.slice(0, 220).trimEnd()}…` : quote;
    const payload = quote ? `Regarding "${formattedQuote}": ${trimmed}` : trimmed;
    await onRequestChanges?.(payload);
    store.setDraft(feedbackDraftKey, '');
    feedbackDraft = '';
    quotedExcerpt = '';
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
      <span
        class="spec-status-dot"
        class:is-approved={isApproved}
        class:is-review={!isApproved}
        aria-hidden="true"
      ></span>
      <span class="spec-title">{isApproved ? 'Spec Approved' : 'Spec Review'}</span>

      {#if workflow?.recommended_team_name}
        <span class="spec-meta">· {workflow.recommended_team_name}</span>
      {:else if workflow?.recommended_bot_names && workflow.recommended_bot_names.length > 0}
        <span class="spec-meta">· {workflow.recommended_bot_names.join(', ')}</span>
      {/if}

      {#if settledDecisionCount > 0}
        <span class="spec-meta">
          · {settledDecisionCount} {settledDecisionCount === 1 ? 'decision' : 'decisions'} settled
        </span>
      {/if}
    </div>

    <div class="spec-head-right">
      {#if canReview && !editing}
        <button type="button" class="edit-spec-btn" onclick={startEdit}>
          <Pencil size={11.5} aria-hidden="true" />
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
        aria-label="Edit specification markdown"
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
    <div
      class="spec-body md-content selectable"
      data-selection-bar-owner
      bind:this={specBodyEl}
      onclick={handleMdClick}
    >
      <SelectionCommentBar
        container={specBodyEl}
        label="Quote in chat"
        icon="quote"
        onCommentSelection={(text) => store.quoteIntoChat('thread', text)}
        secondaryLabel={canReview && onRequestChanges ? 'Request change' : undefined}
        onSecondaryAction={canReview && onRequestChanges ? handleSelectionComment : undefined}
      />
      {@html renderThreadMarkdown(effectiveMarkdown, knownBotNames)}
    </div>
  {/if}

  {#if canReview}
    <div class="spec-footer">
      {#if changesOpen}
        <form class="changes-form" onsubmit={submitFeedback}>
          {#if quotedExcerpt}
            <div class="spec-quote-chip" role="note" aria-label="Highlighted spec passage">
              <span class="spec-quote-bar" aria-hidden="true"></span>
              <span class="spec-quote-text">“{quotedExcerpt}”</span>
              <button
                type="button"
                class="spec-quote-clear"
                aria-label="Remove highlighted quote"
                onclick={() => (quotedExcerpt = '')}
              >
                <X size={11} />
              </button>
            </div>
          {/if}
          <div class="changes-row">
            <input
              bind:this={feedbackInputEl}
              type="text"
              class="changes-input selectable"
              aria-label={quotedExcerpt ? 'Comment on highlighted spec text' : 'Describe changes to request'}
              placeholder={quotedExcerpt ? 'Add your comment on this passage…' : 'Describe changes to request…'}
              bind:value={feedbackDraft}
              oninput={() => store.setDraft(feedbackDraftKey, feedbackDraft)}
              disabled={busy}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  closeFeedbackForm();
                }
              }}
            />
            <button
              type="submit"
              class="approve-btn"
              disabled={busy || !feedbackDraft.trim()}
            >
              <Send size={12} aria-hidden="true" />
              <span>{busy ? 'Sending…' : 'Send'}</span>
            </button>
            <button
              type="button"
              class="icon-cancel-btn"
              onclick={closeFeedbackForm}
              aria-label="Cancel feedback"
            >
              <X size={13} />
            </button>
          </div>
        </form>
      {:else}
        <div class="spec-actions">
          <button
            type="button"
            class="approve-btn"
            disabled={busy}
            onclick={submitApprove}
          >
            <CheckCircle2 size={13} aria-hidden="true" />
            <span>{busy ? 'Starting…' : 'Approve & Implement'}</span>
          </button>
          {#if onRequestChanges}
            <button
              type="button"
              class="sec-btn"
              disabled={busy}
              onclick={() => {
                editing = false;
                quotedExcerpt = '';
                changesOpen = true;
              }}
            >
              <MessageSquare size={12} aria-hidden="true" />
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
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    overflow: hidden;
  }

  .spec-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .spec-head-left,
  .spec-head-right {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .spec-status-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--text-strong);
    flex-shrink: 0;
  }

  .spec-status-dot.is-review {
    background: #f59e0b;
  }

  .spec-status-dot.is-approved {
    background: #22c55e;
  }

  .spec-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .spec-meta {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .edit-spec-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 4px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: color 0.14s ease;
  }

  .edit-spec-btn:hover {
    color: var(--text-strong);
  }

  .edit-spec-btn:focus-visible,
  .approve-btn:focus-visible,
  .sec-btn:focus-visible,
  .icon-cancel-btn:focus-visible,
  .changes-input:focus-visible,
  .spec-editor:focus-visible,
  .spec-quote-clear:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .spec-time {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .spec-body {
    max-height: 420px;
    overflow-y: auto;
    font-size: 13px;
    line-height: 1.54;
    padding: 12px 14px;
    color: var(--text-primary);
    user-select: text;
  }

  .spec-editor-wrap {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
  }

  .spec-editor {
    width: 100%;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--border-medium);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12px;
    line-height: 1.48;
    resize: vertical;
  }

  .editor-actions,
  .spec-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .spec-footer {
    padding: 10px 14px;
    border-top: 1px solid var(--border-subtle);
  }

  .approve-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 8px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .approve-btn:hover:not(:disabled) {
    opacity: 0.88;
  }

  .approve-btn:disabled,
  .sec-btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .sec-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .sec-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .changes-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .changes-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .changes-input {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    color: var(--text-primary);
    font-size: 12px;
  }

  .changes-input:focus {
    border-color: var(--border-medium);
  }

  .spec-quote-chip {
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

  .spec-quote-bar {
    width: 2px;
    align-self: stretch;
    border-radius: 999px;
    background: var(--text-muted);
    flex-shrink: 0;
  }

  .spec-quote-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .spec-quote-clear {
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

  .spec-quote-clear:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .icon-cancel-btn {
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

  .icon-cancel-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }
</style>
