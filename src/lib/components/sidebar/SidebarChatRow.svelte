<script lang="ts">
  import {
    Archive,
    ArchiveRestore,
    Bot,
    Check,
    Columns2,
    GitMerge,
    GitPullRequest,
    Pencil,
    Pin,
    Trash2,
    X
  } from 'lucide-svelte';
  import ChatStatusIcon from '../ChatStatusIcon.svelte';
  import { Badge, IconButton } from '../ui';
  import type { InboxBot } from '../../botInbox';
  import type { ChatSessionStatus } from '../../chatStatus';
  import type { Chat, ChatGitStatus } from '../../types';

  interface Props {
    chat: Chat;
    archived: boolean;
    /** Rendered in the Bot Inbox section: bot attribution, badge, summary and pick-up actions. */
    inbox?: boolean;
    inboxBot?: InboxBot | null;
    status: ChatSessionStatus;
    gitStatus?: ChatGitStatus | null;
    active: boolean;
    unread: boolean;
    attention: number;
    /** Open in the split view beside the active chat. */
    beside: boolean;
    /** Status grouping already conveys running/unread, so the row hides those indicators. */
    hideStatusIndicators: boolean;
    time: { short: string; full: string; iso: string } | null;
    tabStop: boolean;
    moving: boolean;
    renaming: boolean;
    renameDraft: string;
    confirmingDelete: boolean;
    onSelect: () => void;
    onFocus: () => void;
    onKeydown: (e: KeyboardEvent) => void;
    onContextMenu: (e: MouseEvent) => void;
    onFocusOut: (e: FocusEvent) => void;
    onMouseLeave: () => void;
    onFinishRename: (save: boolean, restoreFocus: boolean) => void;
    onStartRename: () => void;
    onToggleBeside: () => void;
    onTogglePin: () => void;
    onArchive: () => void;
    onRestore: () => void;
    onPermanentDelete: () => void;
    onAcceptInbox?: () => void;
    onDismissInbox?: () => void;
  }

  let {
    chat,
    archived,
    inbox = false,
    inboxBot = null,
    status,
    gitStatus = null,
    active,
    unread,
    attention,
    beside,
    hideStatusIndicators,
    time,
    tabStop,
    moving,
    renaming,
    renameDraft = $bindable(),
    confirmingDelete,
    onSelect,
    onFocus,
    onKeydown,
    onContextMenu,
    onFocusOut,
    onMouseLeave,
    onFinishRename,
    onStartRename,
    onToggleBeside,
    onTogglePin,
    onArchive,
    onRestore,
    onPermanentDelete,
    onAcceptInbox,
    onDismissInbox
  }: Props = $props();

  const inboxSummary = $derived(
    (chat.inbox_summary?.trim() || chat.last_message_preview?.trim() || '').replace(/\s+/g, ' ')
  );
  const inboxBadge = $derived(chat.inbox_badge?.trim() || '');

  const showUnread = $derived(unread && !hideStatusIndicators);
  const attentionText = $derived(
    `${attention} clank ${attention === 1 ? 'member needs' : 'members need'} attention`
  );
  const gitStatusTitle = $derived.by(() => {
    if (!gitStatus) return '';
    if (gitStatus.kind === 'pr_open') {
      const prefix = gitStatus.pr_draft ? 'Draft PR' : 'Open PR';
      const num = gitStatus.pr_number ? ` #${gitStatus.pr_number}` : '';
      const titlePart = gitStatus.pr_title ? `: ${gitStatus.pr_title}` : '';
      return `${prefix}${num}${titlePart}`;
    }
    if (gitStatus.pr_number) {
      const titlePart = gitStatus.pr_title ? `: ${gitStatus.pr_title}` : '';
      return `Merged PR #${gitStatus.pr_number}${titlePart}`;
    }
    return gitStatus.detail || 'Merged to main';
  });
  const gitStatusSrLabel = $derived.by(() => {
    if (!gitStatus) return '';
    if (gitStatus.kind === 'pr_open') {
      const prefix = gitStatus.pr_draft ? 'draft pull request' : 'open pull request';
      return gitStatus.pr_number ? `${prefix} #${gitStatus.pr_number}` : prefix;
    }
    return gitStatus.pr_number ? `merged pull request #${gitStatus.pr_number}` : 'merged to main';
  });

  function focusAndSelect(node: HTMLInputElement) {
    requestAnimationFrame(() => {
      node.focus();
      node.select();
    });
  }

  /** Row actions must not bubble into the row's own click/keyboard handling. */
  function action(fn: () => void) {
    return (e: MouseEvent) => {
      e.stopPropagation();
      fn();
    };
  }
</script>

<!-- Key/focus events are delegated from the row's buttons; the <li> itself is never focusable. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<li
  class="sb-item"
  class:inbox
  class:active
  class:confirming={confirmingDelete}
  class:moving
  data-chat-id={chat.id}
  onmouseleave={onMouseLeave}
  onfocusout={onFocusOut}
  onkeydown={onKeydown}
  oncontextmenu={onContextMenu}
>
  {#if renaming}
    <input
      use:focusAndSelect
      class="rename-input"
      bind:value={renameDraft}
      aria-label="Rename chat"
      onblur={() => onFinishRename(true, false)}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Enter') onFinishRename(true, true);
        else if (e.key === 'Escape') {
          e.preventDefault();
          onFinishRename(false, true);
        }
      }}
    />
  {:else}
    <button
      type="button"
      class="sb-chat-btn"
      data-chat-id={chat.id}
      tabindex={tabStop ? 0 : -1}
      aria-current={active ? 'page' : undefined}
      aria-busy={status === 'running' ? 'true' : undefined}
      aria-describedby="sb-row-hint"
      onfocus={onFocus}
      onclick={onSelect}
    >
      {#if !hideStatusIndicators && (status === 'running' || status === 'needs_input')}
        <ChatStatusIcon {status} seed={chat.id} size={15} />
      {/if}
      {#if inbox}
        <span class="inbox-body">
          <span class="chat-title" class:unread={showUnread} title={chat.title}>{chat.title}</span>
          <span class="inbox-meta">
            <Badge tone="muted" size="xs" pill title={inboxBot ? `Prepared by ${inboxBot.name}` : undefined}>
              <Bot size={10} aria-hidden="true" />
              <span class="sr-only">, prepared by </span>
              {inboxBot?.name ?? 'Bot'}
            </Badge>
            {#if inboxBadge}
              <Badge tone="accent" size="xs" pill title={inboxBadge}>
                <span class="sr-only">, </span>{inboxBadge}
              </Badge>
            {/if}
          </span>
          {#if inboxSummary}
            <span class="inbox-summary" title={inboxSummary}>
              <span class="sr-only">, </span>{inboxSummary}
            </span>
          {/if}
        </span>
      {:else}
        <span class="chat-title" class:unread={showUnread} title={chat.title}>{chat.title}</span>
      {/if}
      {#if !archived && gitStatus}
        <span
          class="git-status-badge {gitStatus.kind}"
          title={gitStatusTitle}
          data-git-status={gitStatus.kind}
        >
          {#if gitStatus.kind === 'pr_open'}
            <GitPullRequest size={12} aria-hidden="true" />
          {:else}
            <GitMerge size={12} aria-hidden="true" />
          {/if}
          <span class="sr-only">, {gitStatusSrLabel}</span>
        </span>
      {/if}
      {#if beside}
        <span class="beside-badge" title="Open in split view">
          <Columns2 size={11} aria-hidden="true" />
          <span class="sr-only">, open beside</span>
        </span>
      {/if}
      {#if attention > 0}
        <span class="attention" title={attentionText}>
          <span aria-hidden="true">▲ {attention}</span>
          <span class="sr-only">, {attentionText}</span>
        </span>
      {/if}
      {#if showUnread}
        <span class="unread-dot" aria-hidden="true"></span>
        <span class="sr-only">, unread</span>
      {/if}
      {#if time}
        <time class="chat-time" datetime={time.iso} title={time.full}>{time.short}</time>
      {/if}
    </button>
    <div class="row-actions">
      {#if inbox}
        <IconButton
          class="sb-mini-btn"
          size="xs"
          tabindex={-1}
          title="Pick up"
          ariaLabel={`Pick up ${chat.title}`}
          onclick={action(() => onAcceptInbox?.())}
        >
          <Check size={12} aria-hidden="true" />
        </IconButton>
        <IconButton
          class="sb-mini-btn"
          size="xs"
          tabindex={-1}
          title="Dismiss"
          ariaLabel={`Dismiss ${chat.title} from Bot Inbox`}
          onclick={action(() => onDismissInbox?.())}
        >
          <X size={12} aria-hidden="true" />
        </IconButton>
      {:else if archived}
        <IconButton
          class="sb-mini-btn"
          size="xs"
          tabindex={-1}
          title="Restore chat"
          ariaLabel={`Restore ${chat.title}`}
          onclick={action(onRestore)}
        >
          <ArchiveRestore size={12} aria-hidden="true" />
        </IconButton>
        <IconButton
          class={['sb-mini-btn', { confirming: confirmingDelete }]}
          size="xs"
          variant="danger"
          tabindex={-1}
          title={confirmingDelete ? 'Click again to delete permanently' : 'Delete permanently'}
          ariaLabel={confirmingDelete
            ? `Confirm permanent delete of ${chat.title}`
            : `Delete ${chat.title} permanently`}
          onclick={action(onPermanentDelete)}
        >
          <Trash2 size={12} aria-hidden="true" />
          {#if confirmingDelete}
            <span class="confirm-label" aria-hidden="true">Confirm?</span>
          {/if}
        </IconButton>
      {:else}
        <IconButton
          class="sb-mini-btn"
          size="xs"
          active={beside}
          tabindex={-1}
          disabled={active}
          title={beside ? 'Close split view' : active ? 'Already open' : 'Open beside'}
          ariaLabel={beside ? `Close split view of ${chat.title}` : `Open ${chat.title} beside`}
          aria-pressed={beside}
          onclick={action(onToggleBeside)}
        >
          <Columns2 size={12} aria-hidden="true" />
        </IconButton>
        <IconButton
          class="sb-mini-btn"
          size="xs"
          tabindex={-1}
          title={chat.pinned ? 'Unpin' : 'Pin'}
          ariaLabel={chat.pinned ? `Unpin ${chat.title}` : `Pin ${chat.title}`}
          aria-pressed={chat.pinned}
          onclick={action(onTogglePin)}
        >
          <Pin size={12} aria-hidden="true" />
        </IconButton>
        <IconButton
          class="sb-mini-btn"
          size="xs"
          tabindex={-1}
          title="Rename (F2)"
          ariaLabel={`Rename ${chat.title}`}
          onclick={action(onStartRename)}
        >
          <Pencil size={12} aria-hidden="true" />
        </IconButton>
        <IconButton
          class="sb-mini-btn"
          size="xs"
          tabindex={-1}
          title="Archive"
          ariaLabel={`Archive ${chat.title}`}
          onclick={action(onArchive)}
        >
          <Archive size={12} aria-hidden="true" />
        </IconButton>
      {/if}
    </div>
  {/if}
</li>

<style>
  .sb-item {
    --sb-row-bg: var(--bg-sidebar);
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-md, 8px);
  }

  .sb-item:hover,
  .sb-item:focus-within {
    --sb-row-bg: var(--sidebar-row-hover);
    background: var(--sidebar-row-hover);
  }

  .sb-item.active {
    --sb-row-bg: var(--bg-selected);
    background: var(--bg-selected);
  }

  .sb-item.moving {
    z-index: 3;
    will-change: transform;
  }

  .sb-chat-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: var(--row-h, 32px);
    padding: 4px 8px;
    border: none;
    border-radius: var(--radius-md, 8px);
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-ui, 13.5px);
    text-align: left;
    cursor: pointer;
  }

  .sb-chat-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .sb-item.inbox .sb-chat-btn {
    align-items: flex-start;
    padding-top: 6px;
    padding-bottom: 6px;
  }

  .sb-item.inbox .row-actions {
    align-items: flex-start;
    padding-top: 4px;
  }

  .inbox-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .inbox-body .chat-title {
    flex: none;
  }

  .inbox-meta {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow: hidden;
  }

  .inbox-meta :global(.ui-badge) {
    flex-shrink: 1;
    min-width: 0;
  }

  .inbox-summary {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    color: var(--text-secondary);
    font-size: var(--text-xs, 11.5px);
    line-height: 1.35;
  }

  .chat-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chat-title.unread {
    font-weight: 600;
    color: var(--text-strong);
  }

  .chat-time {
    flex: none;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .git-status-badge {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border-radius: 4px;
  }

  .git-status-badge.merged {
    color: var(--merged);
  }

  .git-status-badge.pr_open {
    color: var(--success);
  }

  .beside-badge {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 16px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .attention {
    flex: none;
    font-size: 10.5px;
    font-weight: 700;
    color: var(--warning);
    font-variant-numeric: tabular-nums;
  }

  .unread-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--unread-dot);
  }

  /* Overlay instead of display:none so revealing actions never shrinks/re-ellipsizes the title. */
  .row-actions {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 4px 0 28px;
    border-radius: 0 var(--radius-md, 8px) var(--radius-md, 8px) 0;
    /* Opaque base under the translucent hover tint so the time label underneath is fully covered. */
    background:
      linear-gradient(to left, var(--sb-row-bg) 70%, transparent),
      linear-gradient(to left, var(--bg-sidebar) 70%, transparent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 100ms ease;
  }

  .sb-item:hover .row-actions,
  .sb-item:focus-within .row-actions,
  .sb-item.confirming .row-actions {
    opacity: 1;
    pointer-events: auto;
  }

  .sb-item .row-actions :global(.sb-mini-btn.confirming),
  .sb-item .row-actions :global(.sb-mini-btn.confirming:hover) {
    width: auto;
    gap: 4px;
    padding: 0 6px;
    border-color: transparent;
    background: var(--danger-fill);
    color: var(--text-on-danger);
  }

  .confirm-label {
    font-size: 11px;
    font-weight: 600;
  }

  .rename-input {
    width: 100%;
    padding: 5px 8px;
    margin: 2px 4px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: none;
    color: var(--text-primary);
    font-size: 13px;
  }
</style>
