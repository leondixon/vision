<script lang="ts">
  import { Check, ChevronDown, Clock, XCircle } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import type { ThreadTaskItem, ThreadTaskStatus } from '../threadTasks';

  interface Props {
    tasks: ThreadTaskItem[];
    layout?: 'inline' | 'rail';
    onSelectTask?: (task: ThreadTaskItem) => void;
  }

  let { tasks, layout = 'inline', onSelectTask }: Props = $props();

  let userExpandedOverride = $state<boolean | null>(null);

  const counts = $derived.by(() => {
    let inProgress = 0;
    let needsInput = 0;
    let failed = 0;
    let done = 0;
    let pending = 0;
    for (const t of tasks) {
      if (t.status === 'in_progress') inProgress++;
      else if (t.status === 'needs_input') needsInput++;
      else if (t.status === 'failed') failed++;
      else if (t.status === 'done') done++;
      else if (t.status === 'pending') pending++;
    }
    return { inProgress, needsInput, failed, done, pending, total: tasks.length };
  });

  const inProgressCount = $derived(counts.inProgress);
  const needsInputCount = $derived(counts.needsInput);
  const failedCount = $derived(counts.failed);
  const doneCount = $derived(counts.done);
  const pendingCount = $derived(counts.pending);
  const totalCount = $derived(counts.total);

  const hasActiveOrAttention = $derived(
    inProgressCount > 0 || needsInputCount > 0 || pendingCount > 0
  );
  const defaultExpanded = $derived(layout === 'rail' ? true : hasActiveOrAttention);
  const expanded = $derived(
    userExpandedOverride !== null ? userExpandedOverride : defaultExpanded
  );

  const overallState = $derived.by((): {
    tone: 'moving' | 'needs_input' | 'failed' | 'done' | 'planned';
    label: string;
  } => {
    if (inProgressCount > 0) {
      return { tone: 'moving', label: 'Moving' };
    }
    if (needsInputCount > 0) {
      return { tone: 'needs_input', label: 'Needs input' };
    }
    if (failedCount > 0) {
      return { tone: 'failed', label: 'Failed' };
    }
    if (totalCount > 0 && doneCount === totalCount) {
      return { tone: 'done', label: 'Done' };
    }
    return { tone: 'planned', label: 'Planned' };
  });

  const donePct = $derived(totalCount > 0 ? Math.min(100, (doneCount / totalCount) * 100) : 0);
  const activePct = $derived.by(() => {
    if (totalCount === 0 || inProgressCount === 0) return 0;
    const raw = (inProgressCount / totalCount) * 100;
    const remaining = Math.max(0, 100 - donePct);
    return Math.min(remaining, Math.max(raw, Math.min(remaining, 14)));
  });

  function toggleExpanded() {
    userExpandedOverride = !expanded;
  }

  function statusAriaPrefix(status: ThreadTaskStatus): string {
    switch (status) {
      case 'pending':
        return 'Planned';
      case 'in_progress':
        return 'In progress';
      case 'needs_input':
        return 'Needs input';
      case 'failed':
        return 'Failed';
      case 'done':
        return 'Done';
    }
  }

  function taskTooltip(task: ThreadTaskItem): string {
    const detail = task.detail?.trim();
    if (detail && detail !== task.title) {
      return `${task.title}\n\n${detail}`;
    }
    return task.title;
  }
</script>

<section
  class="tasks-card"
  class:is-expanded={expanded}
  class:is-rail={layout === 'rail'}
  aria-label={layout === 'inline' ? 'Thread tasks' : undefined}
>
  <button
    type="button"
    class="tasks-header"
    aria-expanded={expanded}
    aria-controls="thread-tasks-list"
    onclick={toggleExpanded}
  >
    <span class="tasks-header-left">
      <span
        class="status-dot is-{overallState.tone}"
        aria-hidden="true"
      ></span>
      <span class="tasks-title">Tasks</span>
      <span class="tasks-state">{overallState.label}</span>
    </span>

    <span class="tasks-header-right">
      <span
        class="progress-track"
        role="progressbar"
        aria-label="Completed tasks"
        aria-valuemin={0}
        aria-valuenow={doneCount}
        aria-valuemax={totalCount}
        aria-valuetext={`${doneCount} of ${totalCount} tasks done`}
      >
        {#if donePct > 0}
          <span class="progress-fill-done" style:width="{donePct}%"></span>
        {/if}
        {#if activePct > 0}
          <span class="progress-fill-active" style:width="{activePct}%"></span>
        {/if}
      </span>
      <span class="progress-count">{doneCount}/{totalCount}</span>
      <span class="chevron-icon" class:is-open={expanded} aria-hidden="true">
        <ChevronDown size={14} strokeWidth={2.1} />
      </span>
    </span>
  </button>

  {#if expanded}
    <div class="tasks-divider" role="presentation"></div>
    <div id="thread-tasks-list" class="tasks-list" role="list">
      {#each tasks as task (task.id)}
        <div class="task-listitem" role="listitem">
          <button
            type="button"
            class="task-row is-{task.status}"
            title={taskTooltip(task)}
            aria-label={`${statusAriaPrefix(task.status)}: ${task.title}, assigned to ${task.botName}`}
            onclick={() => onSelectTask?.(task)}
          >
            <span class="task-icon" aria-hidden="true">
              {#if task.status === 'in_progress'}
                <span class="arc-spinner"></span>
              {:else if task.status === 'done'}
                <span class="done-badge">
                  <Check size={11} strokeWidth={2.75} />
                </span>
              {:else if task.status === 'needs_input'}
                <span class="warn-badge">
                  <Clock size={12} strokeWidth={2.3} />
                </span>
              {:else if task.status === 'pending'}
                <span class="pending-badge"></span>
              {:else}
                <span class="fail-badge">
                  <XCircle size={12} strokeWidth={2.3} />
                </span>
              {/if}
            </span>

            <span class="task-body">
              <span class="task-text">{task.title}</span>

              <span class="bot-pill">
                <BotAvatar shape={task.botShape} color={task.botColor} size={16} />
                <span class="bot-pill-name">{task.botName}</span>
              </span>
            </span>
          </button>
        </div>
      {/each}
    </div>
  {/if}
</section>

<style>
  .tasks-card {
    border-radius: 12px;
    border: 1px solid var(--border, var(--border-medium));
    background: var(--bg-elevated, var(--bg-surface));
    box-shadow: 0 2px 10px rgba(0, 0, 0, 0.22);
    overflow: hidden;
    color: var(--text-primary);
  }

  .tasks-card.is-rail {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    box-shadow: none;
  }

  .tasks-header {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 9px 12px;
    text-align: left;
    background: transparent;
    color: inherit;
    transition: background-color 0.14s ease;
  }

  .tasks-header:hover {
    background: rgba(255, 255, 255, 0.035);
  }

  .tasks-header:focus-visible,
  .task-row:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: -2px;
  }

  .tasks-header-left {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .status-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .status-dot.is-moving {
    background: #3b82f6;
    box-shadow: 0 0 0 3px rgba(59, 130, 246, 0.18);
    animation: tasks-dot-pulse 1.5s ease-in-out infinite;
  }

  .status-dot.is-needs_input {
    background: #f59e0b;
    box-shadow: 0 0 0 3px rgba(245, 158, 11, 0.16);
  }

  .status-dot.is-failed {
    background: #ef4444;
    box-shadow: 0 0 0 3px rgba(239, 68, 68, 0.16);
  }

  .status-dot.is-done {
    background: #22c55e;
  }

  .status-dot.is-planned {
    background: var(--text-muted);
    opacity: 0.7;
  }

  @keyframes tasks-dot-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.48;
      transform: scale(0.84);
    }
  }

  .tasks-title {
    font-size: 13px;
    font-weight: 650;
    letter-spacing: -0.01em;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .tasks-state {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .tasks-header-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .progress-track {
    width: 44px;
    height: 5px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.1);
    overflow: hidden;
    display: flex;
    align-items: stretch;
  }

  .progress-fill-done {
    height: 100%;
    background: #22c55e;
    transition: width 0.25s ease;
  }

  .progress-fill-active {
    height: 100%;
    background: #3b82f6;
    transition: width 0.25s ease;
    animation: tasks-bar-pulse 1.6s ease-in-out infinite;
  }

  @keyframes tasks-bar-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.55;
    }
  }

  .progress-count {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-secondary);
    font-variant-numeric: tabular-nums;
  }

  .chevron-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    transition: transform 0.16s ease, color 0.14s ease;
  }

  .chevron-icon.is-open {
    transform: rotate(180deg);
  }

  .tasks-header:hover .chevron-icon {
    color: var(--text-secondary);
  }

  .tasks-divider {
    height: 1px;
    background: var(--border, var(--border-subtle));
    width: 100%;
  }

  .tasks-list {
    max-height: 240px;
    overflow-y: auto;
    padding: 4px 0;
  }

  .tasks-card.is-rail .tasks-list {
    max-height: none;
    overflow-y: visible;
    padding: 4px 0;
  }

  .task-listitem {
    display: block;
  }

  .tasks-card.is-rail .task-listitem + .task-listitem {
    border-top: 1px solid var(--border-subtle);
  }

  .task-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6.5px 12px;
    text-align: left;
    background: transparent;
    transition: background-color 0.12s ease;
  }

  .tasks-card.is-rail .task-row {
    align-items: flex-start;
    gap: 9px;
    padding: 8.5px 12px;
  }

  .tasks-card.is-rail .task-icon {
    margin-top: 1px;
  }

  .task-body {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .tasks-card.is-rail .task-body {
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }

  .task-row:hover {
    background: rgba(255, 255, 255, 0.045);
  }

  .task-icon {
    width: 18px;
    height: 18px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .arc-spinner {
    width: 15px;
    height: 15px;
    border-radius: 50%;
    border: 2px solid rgba(59, 130, 246, 0.22);
    border-top-color: #3b82f6;
    border-right-color: #3b82f6;
    animation: tasks-arc-spin 0.85s linear infinite;
  }

  @keyframes tasks-arc-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .done-badge {
    width: 17px;
    height: 17px;
    border-radius: 50%;
    background: rgba(34, 197, 94, 0.16);
    color: #4ade80;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .warn-badge {
    width: 17px;
    height: 17px;
    border-radius: 50%;
    background: rgba(245, 158, 11, 0.16);
    color: #f59e0b;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .fail-badge {
    width: 17px;
    height: 17px;
    border-radius: 50%;
    background: rgba(239, 68, 68, 0.16);
    color: #ef4444;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .pending-badge {
    width: 15px;
    height: 15px;
    border-radius: 50%;
    border: 1.5px solid var(--text-muted);
    opacity: 0.65;
    display: inline-block;
    box-sizing: border-box;
  }

  .task-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.75px;
    line-height: 1.35;
    color: var(--text-primary);
  }

  .tasks-card.is-rail .task-text {
    width: 100%;
    white-space: normal;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    line-height: 1.38;
    word-break: break-word;
  }

  .task-row.is-in_progress .task-text,
  .task-row.is-needs_input .task-text {
    color: var(--text-primary);
    font-weight: 500;
  }

  .task-row.is-pending .task-text,
  .task-row.is-done .task-text {
    color: var(--text-secondary);
    font-weight: 400;
  }

  .bot-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px 2px 5px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    line-height: 1.2;
    max-width: 140px;
    flex-shrink: 0;
  }

  .tasks-card.is-rail .bot-pill {
    max-width: 100%;
    padding: 1.5px 7px 1.5px 4px;
    font-size: 11px;
    background: var(--bg-chat);
  }

  .tasks-card.is-rail .progress-track {
    width: 36px;
  }

  .bot-pill-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Light theme polish */
  :global(:root[data-theme="light"]) .tasks-card {
    background: #ffffff;
    border-color: rgba(0, 0, 0, 0.11);
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.055);
  }

  :global(:root[data-theme="light"]) .tasks-card.is-rail {
    background: #ffffff;
    border-color: var(--border-subtle);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.04);
  }

  :global(:root[data-theme="light"]) .tasks-header:hover {
    background: rgba(0, 0, 0, 0.03);
  }

  :global(:root[data-theme="light"]) .task-row:hover {
    background: rgba(0, 0, 0, 0.038);
  }

  :global(:root[data-theme="light"]) .progress-track {
    background: rgba(0, 0, 0, 0.09);
  }

  :global(:root[data-theme="light"]) .tasks-divider {
    background: rgba(0, 0, 0, 0.08);
  }

  :global(:root[data-theme="light"]) .done-badge {
    background: rgba(34, 197, 94, 0.15);
    color: #16a34a;
  }

  :global(:root[data-theme="light"]) .warn-badge {
    background: rgba(245, 158, 11, 0.15);
    color: #d97706;
  }

  :global(:root[data-theme="light"]) .fail-badge {
    background: rgba(239, 68, 68, 0.14);
    color: #dc2626;
  }

  :global(:root[data-theme="light"]) .bot-pill {
    background: #f4f4f5;
    border-color: rgba(0, 0, 0, 0.09);
    color: #3f3f46;
  }

  :global(:root[data-theme="light"]) .tasks-card.is-rail .bot-pill {
    background: #f4f4f5;
  }

  @media (prefers-reduced-motion: reduce) {
    .status-dot.is-moving,
    .progress-fill-active,
    .arc-spinner {
      animation: none;
    }
  }
</style>
