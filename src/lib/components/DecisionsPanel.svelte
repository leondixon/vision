<script module lang="ts">
  export interface DecisionItem {
    id: string;
    title: string;
    summary: string;
    status: 'open' | 'resolved' | string;
    resolution: string;
    sub_thread_id?: string | null;
    side_thread_id?: string | null;
    message_count?: number;
  }
</script>

<script lang="ts">
  import {
    Check,
    Plus,
    ChevronDown,
    ChevronRight,
    MessageSquare,
    ArrowRight
  } from 'lucide-svelte';

  interface Props {
    decisions: DecisionItem[];
    mode?: 'main' | 'side';
    activeDecisionId?: string | null;
    title?: string;
    onSelectDecision: (decision: DecisionItem) => void;
    onCreateDecision: (title: string, summary: string) => Promise<void> | void;
    onToggleResolve?: (decision: DecisionItem) => void;
  }

  let {
    decisions,
    mode = 'main',
    activeDecisionId = null,
    title = 'Decisions',
    onSelectDecision,
    onCreateDecision,
    onToggleResolve
  }: Props = $props();

  let collapsed = $state(false);
  let showAddForm = $state(false);
  let draftTitle = $state('');
  let draftSummary = $state('');
  let creating = $state(false);

  const openDecisions = $derived(decisions.filter((d) => d.status !== 'resolved'));
  const resolvedDecisions = $derived(decisions.filter((d) => d.status === 'resolved'));
  const sortedDecisions = $derived([...openDecisions, ...resolvedDecisions]);

  const openCount = $derived(openDecisions.length);
  const resolvedCount = $derived(resolvedDecisions.length);

  function toggleCollapsed() {
    collapsed = !collapsed;
  }

  function openAddForm(e: MouseEvent) {
    e.stopPropagation();
    collapsed = false;
    showAddForm = !showAddForm;
  }

  function cancelAdd() {
    showAddForm = false;
    draftTitle = '';
    draftSummary = '';
  }

  async function submitAdd(e?: SubmitEvent) {
    e?.preventDefault();
    const cleanTitle = draftTitle.trim();
    const cleanSummary = draftSummary.trim();
    if (!cleanTitle || creating) return;
    creating = true;
    try {
      await onCreateDecision(cleanTitle, cleanSummary);
      draftTitle = '';
      draftSummary = '';
      showAddForm = false;
    } finally {
      creating = false;
    }
  }

  function handleFormKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      cancelAdd();
    }
  }

  function handleStatusClick(e: MouseEvent, decision: DecisionItem) {
    if (!onToggleResolve) return;
    e.stopPropagation();
    onToggleResolve(decision);
  }
</script>

<section class="decisions-panel" class:is-side={mode === 'side'}>
  <div class="panel-header">
    <button
      type="button"
      class="header-toggle"
      onclick={toggleCollapsed}
      aria-expanded={!collapsed}
    >
      <span class="chevron" aria-hidden="true">
        {#if collapsed}
          <ChevronRight size={14} />
        {:else}
          <ChevronDown size={14} />
        {/if}
      </span>

      <span class="panel-title">{title}</span>

      {#if openCount > 0}
        <span class="panel-count" title="{openCount} open">
          {openCount} open
        </span>
      {:else if resolvedCount > 0}
        <span class="panel-count" title="{resolvedCount} resolved">
          All resolved
        </span>
      {/if}
    </button>

    <button type="button" class="add-btn" onclick={openAddForm}>
      <Plus size={13} />
      <span>Add</span>
    </button>
  </div>

  {#if !collapsed}
    {#if showAddForm}
      <form class="add-form" onsubmit={submitAdd}>
        <input
          type="text"
          class="form-input"
          placeholder="Decision to make…"
          bind:value={draftTitle}
          onkeydown={handleFormKeydown}
          disabled={creating}
          required
        />
        <input
          type="text"
          class="form-input is-secondary"
          placeholder="Optional context or options…"
          bind:value={draftSummary}
          onkeydown={handleFormKeydown}
          disabled={creating}
        />
        <div class="form-actions">
          <button type="button" class="form-btn-cancel" onclick={cancelAdd} disabled={creating}>
            Cancel
          </button>
          <button
            type="submit"
            class="form-btn-submit"
            disabled={!draftTitle.trim() || creating}
          >
            {creating ? 'Adding…' : 'Add decision'}
          </button>
        </div>
      </form>
    {/if}

    {#if sortedDecisions.length === 0}
      {#if !showAddForm}
        <div class="empty-state">
          No decisions tracked yet. Add one to align in a focused sub-chat.
        </div>
      {/if}
    {:else}
      <div class="decision-list" role="list">
        {#each sortedDecisions as decision (decision.id)}
          {@const isResolved = decision.status === 'resolved'}
          {@const isActive = activeDecisionId === decision.id}
          {@const msgCount = decision.message_count ?? 0}

          <div
            class="decision-row"
            class:is-resolved={isResolved}
            class:is-active={isActive}
            role="listitem"
          >
            {#if onToggleResolve}
              <button
                type="button"
                class="status-btn"
                class:is-resolved={isResolved}
                title={isResolved ? 'Mark as open' : 'Mark as resolved'}
                aria-label={isResolved
                  ? `Mark ${decision.title} as open`
                  : `Mark ${decision.title} as resolved`}
                onclick={(e) => handleStatusClick(e, decision)}
              >
                {#if isResolved}
                  <Check size={13} class="status-check-icon" />
                {:else}
                  <span class="row-dot" aria-hidden="true"></span>
                {/if}
              </button>
            {:else}
              <span class="status-icon" aria-hidden="true">
                {#if isResolved}
                  <Check size={13} class="status-check-icon" />
                {:else}
                  <span class="row-dot" aria-hidden="true"></span>
                {/if}
              </span>
            {/if}

            <button
              type="button"
              class="row-main-btn"
              onclick={() => onSelectDecision(decision)}
            >
              <span class="row-copy">
                <span class="row-title">{decision.title}</span>
                {#if isResolved && decision.resolution}
                  <span class="row-resolution">{decision.resolution}</span>
                {:else if !isResolved && decision.summary}
                  <span class="row-summary">{decision.summary}</span>
                {/if}
              </span>

              <span class="row-right">
                {#if msgCount > 0}
                  <span class="msg-pill" title="{msgCount} messages">
                    <MessageSquare size={11} />
                    <span>{msgCount}</span>
                  </span>
                {/if}

                {#if isResolved}
                  <span class="cue is-reopen">Reopen chat</span>
                {:else}
                  <span class="cue is-discuss">
                    <span>Discuss</span>
                    <ArrowRight size={12} />
                  </span>
                {/if}
              </span>
            </button>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</section>

<style>
  .decisions-panel {
    display: flex;
    flex-direction: column;
    background: transparent;
    border: none;
    border-radius: 0;
    color: var(--text-primary);
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 2px;
    background: transparent;
  }

  .decisions-panel.is-side .panel-header {
    padding: 4px 2px;
  }

  .header-toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-strong);
    cursor: pointer;
    text-align: left;
    flex-wrap: wrap;
  }

  .chevron {
    display: inline-flex;
    align-items: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .panel-title {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: 0.01em;
  }

  .panel-count {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .add-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    flex-shrink: 0;
    transition:
      background-color 0.14s ease,
      color 0.14s ease;
  }

  .add-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .add-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 2px;
    border-top: 1px solid var(--border-subtle);
    background: transparent;
  }

  .decisions-panel.is-side .add-form {
    padding: 7px 2px;
  }

  .form-input {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .form-input.is-secondary {
    font-size: 12px;
  }

  .form-input:focus {
    border-color: var(--border-medium);
  }

  .form-input::placeholder {
    color: var(--text-muted);
  }

  .form-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 2px;
  }

  .form-btn-cancel {
    padding: 4px 9px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .form-btn-cancel:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .form-btn-submit {
    padding: 4px 11px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .form-btn-submit:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .empty-state {
    padding: 8px 2px;
    font-size: 12px;
    color: var(--text-muted);
  }

  .decision-list {
    display: flex;
    flex-direction: column;
    margin-top: 2px;
  }

  .decision-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 4px;
    border-radius: 8px;
    border-bottom: 1px solid var(--border-subtle);
    transition: background-color 0.14s ease;
  }

  .decision-row:last-child {
    border-bottom: none;
  }

  .decision-row:hover {
    background: var(--bg-surface-hover);
  }

  .decision-row.is-active {
    background: var(--bg-surface-hover);
  }

  .decision-row.is-resolved .row-title {
    color: var(--text-secondary);
  }

  .row-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #d99b26;
    display: inline-block;
  }

  :global(.status-check-icon) {
    color: var(--text-muted);
  }

  .status-btn,
  .status-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 6px;
    flex-shrink: 0;
  }

  .status-btn {
    border: none;
    background: transparent;
    padding: 0;
    cursor: pointer;
  }

  .status-btn:hover {
    background: var(--bg-composer);
  }

  .row-main-btn {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex: 1;
    min-width: 0;
    padding: 7px 2px;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .decisions-panel.is-side .row-main-btn {
    padding: 6px 2px;
  }

  .row-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .row-title {
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-strong);
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-summary,
  .row-resolution {
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-right {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .msg-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--text-muted);
    background: transparent;
    border: 1px solid var(--border-subtle);
  }

  .cue {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
  }

  .cue.is-discuss {
    color: var(--text-secondary);
  }

  .decision-row:hover .cue.is-discuss {
    color: var(--text-strong);
  }

  .cue.is-reopen {
    color: var(--text-muted);
  }

  .decision-row:hover .cue.is-reopen {
    color: var(--text-primary);
  }
</style>
