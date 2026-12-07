<script lang="ts">
  import {
    FileText,
    CheckCircle2,
    CircleDot,
    MessageSquare,
    Maximize2,
    Minimize2
  } from 'lucide-svelte';
  import { summarizeMessage } from '../messageSummary';

  interface Props {
    content: string;
    expanded?: boolean;
    replyCount?: number;
    openDecisionCount?: number;
    resolvedDecisionCount?: number;
    hasSideThread?: boolean;
    onOpenSideThread: () => void;
    onToggleExpand: () => void;
  }

  let {
    content,
    expanded = false,
    replyCount = 0,
    openDecisionCount = 0,
    resolvedDecisionCount = 0,
    hasSideThread = false,
    onOpenSideThread,
    onToggleExpand
  }: Props = $props();

  const summaryData = $derived(summarizeMessage(content));

  const decisionLabel = $derived(
    openDecisionCount === 1 ? '1 open decision' : `${openDecisionCount} open decisions`
  );

  function handleCardClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest('button, a')) return;
    const selection = typeof window !== 'undefined' ? window.getSelection()?.toString().trim() : '';
    if (selection) return;
    onOpenSideThread();
  }

  function handleCardKeydown(e: KeyboardEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest('button, a')) return;
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      onOpenSideThread();
    }
  }

  function handleToggleExpand(e: MouseEvent) {
    e.stopPropagation();
    onToggleExpand();
  }

  function handleOpenThreadClick(e: MouseEvent) {
    e.stopPropagation();
    onOpenSideThread();
  }
</script>

{#if !expanded}
  <div
    class="summary-card"
    role="button"
    tabindex="0"
    onclick={handleCardClick}
    onkeydown={handleCardKeydown}
    aria-label="Open side thread for {summaryData.title}"
  >
    <div class="card-header">
      <div class="header-main">
        <span class="doc-icon" aria-hidden="true">
          <FileText size={15} />
        </span>
        <span class="card-title selectable">{summaryData.title}</span>
      </div>

      <div class="header-badges">
        <span class="meta-pill">{summaryData.kindLabel} · {summaryData.wordCount} words</span>

        {#if openDecisionCount > 0}
          <span class="decision-chip is-open">
            <CircleDot size={12} />
            <span>{decisionLabel}</span>
          </span>
        {:else if resolvedDecisionCount > 0}
          <span class="decision-chip is-resolved">
            <CheckCircle2 size={12} />
            <span>All resolved</span>
          </span>
        {/if}
      </div>
    </div>

    <div class="card-body">
      <p class="summary-text selectable">{summaryData.summary}</p>

      {#if summaryData.bullets.length > 0}
        <ul class="bullet-list selectable">
          {#each summaryData.bullets as bullet}
            <li>{bullet}</li>
          {/each}
        </ul>
      {/if}
    </div>

    <div class="card-footer">
      <button
        type="button"
        class="btn-primary"
        class:has-thread={hasSideThread || replyCount > 0}
        onclick={handleOpenThreadClick}
      >
        <MessageSquare size={13} />
        <span>Open side thread</span>
        {#if replyCount > 0}
          <span class="reply-count">{replyCount}</span>
        {/if}
      </button>

      <button type="button" class="btn-secondary" onclick={handleToggleExpand}>
        <Maximize2 size={12} />
        <span>Show full</span>
      </button>
    </div>
  </div>
{:else}
  <div class="expanded-bar">
    <div class="expanded-meta">
      <FileText size={13} />
      <span class="expanded-title">{summaryData.title}</span>
      <span class="meta-pill">{summaryData.kindLabel} · {summaryData.wordCount} words</span>
    </div>

    <div class="expanded-actions">
      <button type="button" class="btn-secondary" onclick={handleOpenThreadClick}>
        <MessageSquare size={12} />
        <span>Open side thread</span>
        {#if replyCount > 0}
          <span class="reply-count-subtle">{replyCount}</span>
        {/if}
      </button>

      <button type="button" class="btn-secondary" onclick={handleToggleExpand}>
        <Minimize2 size={12} />
        <span>Show summary</span>
      </button>
    </div>
  </div>
{/if}

<style>
  .summary-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    cursor: pointer;
    transition:
      background-color 0.15s ease,
      border-color 0.15s ease,
      box-shadow 0.15s ease;
    text-align: left;
  }

  .summary-card:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .summary-card:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .card-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .header-main {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1 1 200px;
  }

  .doc-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    flex-shrink: 0;
  }

  .card-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.3;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .header-badges {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .meta-pill {
    display: inline-flex;
    align-items: center;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
    white-space: nowrap;
  }

  .decision-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }

  .decision-chip.is-open {
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
  }

  .decision-chip.is-resolved {
    color: #22c55e;
    background: rgba(34, 197, 94, 0.14);
    border: 1px solid rgba(34, 197, 94, 0.3);
  }

  .card-body {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .summary-text {
    margin: 0;
    font-size: 13px;
    line-height: 1.48;
    color: var(--text-primary);
  }

  .bullet-list {
    margin: 0;
    padding-left: 16px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12.5px;
    line-height: 1.42;
    color: var(--text-secondary);
  }

  .bullet-list li::marker {
    color: var(--text-muted);
  }

  .card-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border-subtle);
    flex-wrap: wrap;
  }

  .btn-primary {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border-radius: 8px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition:
      background-color 0.14s ease,
      border-color 0.14s ease,
      filter 0.14s ease;
  }

  .btn-primary:hover {
    filter: brightness(1.08);
    border-color: var(--accent-color);
  }

  .btn-primary.has-thread {
    border-color: var(--accent-color);
  }

  .reply-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    background: var(--accent-color);
    color: #ffffff;
  }

  .reply-count-subtle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .btn-secondary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color 0.14s ease,
      border-color 0.14s ease,
      color 0.14s ease;
  }

  .btn-secondary:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .expanded-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
    padding: 7px 10px;
    margin-bottom: 8px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .expanded-meta {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--text-secondary);
  }

  .expanded-title {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 240px;
  }

  .expanded-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
</style>
