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
    CheckCircle2,
    CircleDot,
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
  let summaryExpanded = $state(false);
  let showAddForm = $state(false);
  let draftTitle = $state('');
  let draftSummary = $state('');
  let creating = $state(false);

  const openDecisions = $derived(decisions.filter((d) => d.status !== 'resolved'));
  const resolvedDecisions = $derived(decisions.filter((d) => d.status === 'resolved'));
  const sortedDecisions = $derived([...openDecisions, ...resolvedDecisions]);

  const openCount = $derived(openDecisions.length);
  const resolvedCount = $derived(resolvedDecisions.length);
  const allDone = $derived(decisions.length > 0 && openCount === 0);

  const summaryBannerText = $derived.by(() => {
    if (decisions.length === 0) return '';
    if (openCount > 0) {
      return openDecisions.map((d) => d.title).join(' · ');
    }
    const resolvedTitles = resolvedDecisions.map((d) => d.title).join(' · ');
    return `All ${resolvedCount} resolved: ${resolvedTitles}`;
  });

  const isSummaryLong = $derived(summaryBannerText.length > 105 || openCount > 2 || resolvedCount > 3);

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
        <span class="count-badge is-open" title="{openCount} open">
          <CircleDot size={11} />
          <span>{openCount}</span>
        </span>
      {/if}

      {#if resolvedCount > 0}
        <span class="count-badge is-resolved" title="{resolvedCount} resolved">
          <CheckCircle2 size={11} />
          <span>{resolvedCount}</span>
        </span>
      {/if}

      {#if allDone}
        <span class="all-done-badge">
          <CheckCircle2 size={12} />
          <span>All done</span>
        </span>
      {/if}
    </button>

    <button type="button" class="add-btn" onclick={openAddForm}>
      <Plus size={13} />
      <span>Add</span>
    </button>
  </div>

  {#if !collapsed}
    {#if summaryBannerText}
      <div class="summary-strip">
        <p class="summary-clamp" class:is-expanded={summaryExpanded}>
          {#if openCount > 0}
            <span class="summary-prefix">To decide:</span>
          {/if}
          {summaryBannerText}
        </p>

        {#if isSummaryLong}
          <button
            type="button"
            class="more-toggle"
            onclick={() => (summaryExpanded = !summaryExpanded)}
          >
            {summaryExpanded ? 'Less' : 'More'}
          </button>
        {/if}
      </div>
    {/if}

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
                  <CheckCircle2 size={15} color="#22c55e" />
                {:else}
                  <CircleDot size={15} color="#f59e0b" />
                {/if}
              </button>
            {:else}
              <span class="status-icon" aria-hidden="true">
                {#if isResolved}
                  <CheckCircle2 size={15} color="#22c55e" />
                {:else}
                  <CircleDot size={15} color="#f59e0b" />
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
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    overflow: hidden;
  }

  .panel-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 9px 12px;
    background: var(--bg-surface);
  }

  .decisions-panel.is-side .panel-header {
    padding: 8px 10px;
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

  .count-badge {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 7px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
  }

  .count-badge.is-open {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
  }

  .count-badge.is-resolved {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .all-done-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.32);
  }

  .add-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 9px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
    transition:
      background-color 0.14s ease,
      border-color 0.14s ease;
  }

  .add-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .summary-strip {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 12px 8px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-composer);
  }

  .decisions-panel.is-side .summary-strip {
    padding: 6px 10px 7px;
  }

  .summary-clamp {
    margin: 0;
    font-size: 12px;
    line-height: 1.42;
    color: var(--text-secondary);
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    flex: 1;
    min-width: 0;
  }

  .summary-clamp.is-expanded {
    display: block;
    -webkit-line-clamp: unset;
    line-clamp: unset;
    overflow: visible;
  }

  .summary-prefix {
    font-weight: 600;
    color: var(--text-primary);
    margin-right: 4px;
  }

  .more-toggle {
    padding: 1px 6px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .more-toggle:hover {
    background: var(--accent-soft);
  }

  .add-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 9px 12px;
    border-top: 1px solid var(--border-subtle);
    background: var(--bg-chat);
  }

  .decisions-panel.is-side .add-form {
    padding: 8px 10px;
  }

  .form-input {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 9px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12.5px;
    outline: none;
  }

  .form-input.is-secondary {
    font-size: 12px;
  }

  .form-input:focus {
    border-color: var(--accent-color);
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
    border: 1px solid var(--border-subtle);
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
    padding: 4px 10px;
    border-radius: 7px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .form-btn-submit:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .empty-state {
    padding: 10px 12px;
    border-top: 1px solid var(--border-subtle);
    font-size: 12px;
    color: var(--text-muted);
  }

  .decision-list {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border-subtle);
  }

  .decision-row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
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
    background: var(--accent-soft);
  }

  .decision-row.is-resolved .row-title {
    color: var(--text-secondary);
  }

  .status-btn,
  .status-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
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
    padding: 8px 4px;
    border: none;
    background: transparent;
    color: inherit;
    text-align: left;
    cursor: pointer;
  }

  .decisions-panel.is-side .row-main-btn {
    padding: 7px 2px;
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
    font-weight: 600;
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

  .row-resolution {
    color: #22c55e;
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
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .cue {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .cue.is-discuss {
    color: var(--accent-color);
  }

  .cue.is-reopen {
    color: var(--text-muted);
    font-weight: 500;
  }

  .decision-row:hover .cue.is-reopen {
    color: var(--text-primary);
  }
</style>
