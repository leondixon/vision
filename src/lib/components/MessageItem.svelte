<script lang="ts">
  import { onDestroy, tick, type Snippet } from 'svelte';
  import InlineTerminalCard from './InlineTerminalCard.svelte';
  import MessageActionsBar from './message/MessageActionsBar.svelte';
  import MessageActivityDisclosure from './message/MessageActivityDisclosure.svelte';
  import MessageAttachments from './message/MessageAttachments.svelte';
  import MessageContextPills from './message/MessageContextPills.svelte';
  import MessageDocChips from './message/MessageDocChips.svelte';
  import MessageEditBox from './message/MessageEditBox.svelte';
  import MessageMarkdown from './message/MessageMarkdown.svelte';
  import TurnFilesBar from './message/TurnFilesBar.svelte';
  import UserMessageBubble from './message/UserMessageBubble.svelte';
  import { formatClockTime, stripAcpActivityMarkers } from '../markdown';
  import { extractEditedFiles, filterVisibleToolCalls } from '../toolSteps';
  import { store } from '../stores/app.svelte';
  import { terminalStore } from '../stores/terminal.svelte';
  import type { ChatMessage } from '../types';

  interface Props {
    message: ChatMessage;
    isLastAssistant?: boolean;
    isLastUser?: boolean;
    contentOverride?: string | null;
    /** `created_at` of the user message that opened this turn (avoids an O(n) lookup per row). */
    turnStartedAt?: string | null;
    /** Briefly flash the row after a jump-to-message. */
    highlighted?: boolean;
    /**
     * Live shell for the in-flight reply: same row structure as the final message so the
     * `chat:done` swap doesn't shift layout. The footer slot hosts the live status row.
     */
    streaming?: boolean;
    streamingFooter?: Snippet;
    hasPendingInput?: boolean;
    /** Last row in the transcript: its hover actions stay visible. */
    isLastMessage?: boolean;
    /** Owning chat (split panes may render a chat that isn't active); defaults to `message.chat_id`. */
    chatId?: string;
  }

  let {
    message,
    isLastAssistant = false,
    isLastUser = false,
    contentOverride = null,
    turnStartedAt = null,
    highlighted = false,
    streaming = false,
    streamingFooter,
    hasPendingInput = false,
    isLastMessage = false,
    chatId
  }: Props = $props();

  const DELETE_UNDO_MS = 5000;

  let rowEl = $state<HTMLElement | null>(null);
  let actionsBar = $state<ReturnType<typeof MessageActionsBar> | null>(null);

  let editing = $state(false);
  let moreOpen = $state(false);
  let rawView = $state(false);
  let pendingDelete = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | null = null;
  let deleteToastId: string | null = null;

  const isUser = $derived(message.role === 'user');
  const displayContent = $derived(
    isUser
      ? message.content
      : streaming
        ? message.content
        : contentOverride !== null
          ? contentOverride
          : stripAcpActivityMarkers(message.content)
  );
  const contextItems = $derived(message.context_items ?? []);

  const toolCalls = $derived(isUser ? [] : filterVisibleToolCalls(message.tool_calls ?? []));
  const thoughts = $derived(
    isUser ? [] : (message.thoughts ?? []).filter((t) => t.trim().length > 0)
  );
  const planEntries = $derived(isUser ? [] : (message.plan ?? []));
  const hasActivity = $derived(
    toolCalls.length > 0 || thoughts.length > 0 || planEntries.length > 0
  );
  const detailMode = $derived(store.transcriptDetailMode);
  // 'thinking' lifts thoughts out of the collapsed disclosure; tool detail stays tucked away.
  const inlineThoughts = $derived(detailMode === 'thinking' && !streaming ? thoughts : []);
  const panelThoughts = $derived(detailMode === 'thinking' ? [] : thoughts);

  const editedFiles = $derived(streaming || isUser ? [] : extractEditedFiles(toolCalls));
  const targetChatId = $derived(chatId ?? message.chat_id ?? store.activeChatId ?? '');
  const isLastRow = $derived(isLastMessage || isLastAssistant);

  const metaTime = $derived(formatClockTime(message.created_at));
  const metaText = $derived([message.model, metaTime].filter(Boolean).join(' · '));

  const hasVisibleBody = $derived(
    streaming ||
      editing ||
      displayContent.trim().length > 0 ||
      message.attachments.length > 0 ||
      contextItems.length > 0 ||
      hasActivity
  );

  const inlineTerminals = $derived(
    isUser ? [] : terminalStore.inlineEntriesForMessage(message.id)
  );

  function startEdit() {
    editing = true;
  }

  async function closeEdit() {
    editing = false;
    await tick();
    actionsBar?.focusEditTrigger();
  }

  async function saveEdit(text: string) {
    await store.editMessage(message.id, text);
    await closeEdit();
  }

  function findFocusTargetAfterRemoval(): HTMLElement | null {
    if (!rowEl) return null;
    // Rows sit inside per-message transition wrappers, so walk the transcript rather than siblings.
    const scope = rowEl.closest('.messages-inner') ?? rowEl.parentElement;
    const rows = Array.from(scope?.querySelectorAll<HTMLElement>('.msg-row') ?? []);
    const idx = rows.indexOf(rowEl);
    const next = idx >= 0 ? (rows[idx + 1] ?? null) : null;
    const prev = idx > 0 ? rows[idx - 1] : null;
    for (const row of [next, prev]) {
      const target = row?.querySelector<HTMLElement>('.act-btn, button, a[href]');
      if (target) return target;
    }
    return null;
  }

  async function requestDelete() {
    const hadFocus = rowEl?.contains(document.activeElement) ?? false;
    const focusTarget = hadFocus ? findFocusTargetAfterRemoval() : null;
    pendingDelete = true;
    deleteToastId = store.showToast('Message deleted', {
      actionLabel: 'Undo',
      onAction: () => void undoDelete(),
      durationMs: DELETE_UNDO_MS
    });
    deleteTimer = setTimeout(commitDelete, DELETE_UNDO_MS);
    if (!hadFocus) return;
    await tick();
    if (focusTarget?.isConnected) {
      focusTarget.focus();
    } else {
      window.dispatchEvent(new CustomEvent('clankers:focus-composer'));
    }
  }

  function commitDelete() {
    deleteTimer = null;
    // Toasts pause while hovered/focused; keep Undo honoured until the toast is gone.
    if (deleteToastId && store.toasts.some((t) => t.id === deleteToastId)) {
      deleteTimer = setTimeout(commitDelete, 500);
      return;
    }
    deleteToastId = null;
    void store.deleteMessage(message.id).finally(() => {
      pendingDelete = false;
    });
  }

  async function undoDelete() {
    if (deleteTimer) clearTimeout(deleteTimer);
    deleteTimer = null;
    deleteToastId = null;
    pendingDelete = false;
    await tick();
    rowEl?.querySelector<HTMLElement>('.act-btn.danger, .act-btn.more-btn')?.focus();
  }

  onDestroy(() => {
    if (!deleteTimer) return;
    clearTimeout(deleteTimer);
    deleteTimer = null;
    if (deleteToastId) store.dismissToast(deleteToastId);
    void store.deleteMessage(message.id);
  });
</script>

{#if hasVisibleBody && !pendingDelete}
<article
  bind:this={rowEl}
  class="msg-row"
  class:user={isUser}
  class:streaming
  class:last-assistant={isLastAssistant}
  class:last-user={isLastUser}
  class:last-row={isLastRow}
  class:menu-open={moreOpen}
  class:highlighted
  data-message-id={streaming ? undefined : message.id}
  aria-label={streaming
    ? hasPendingInput
      ? 'Assistant waiting for your input'
      : 'Assistant responding'
    : isUser
      ? 'Your message'
      : 'Assistant message'}
  aria-busy={streaming && !hasPendingInput ? 'true' : undefined}
>
  <div class="msg-body">
    <div class="msg-content-col" class:editing>
      {#if hasActivity}
        <MessageActivityDisclosure
          {toolCalls}
          thoughts={panelThoughts}
          {planEntries}
          {streaming}
          createdAt={message.created_at}
          {turnStartedAt}
        />
      {/if}

      {#if inlineThoughts.length > 0}
        <div class="msg-thoughts selectable" role="note" aria-label="Agent thoughts">
          {#each inlineThoughts as thought, i (i)}
            <p>{thought}</p>
          {/each}
        </div>
      {/if}

      {#if contextItems.length > 0}
        <MessageContextPills items={contextItems} />
      {/if}

      {#if message.attachments.length > 0}
        <MessageAttachments attachments={message.attachments} />
      {/if}

      {#if editing}
        <MessageEditBox initialContent={message.content} onSave={saveEdit} onCancel={closeEdit} />
      {:else if streaming}
        <MessageMarkdown content={displayContent} streaming messageId={message.id} chatId={targetChatId} />
      {:else if displayContent.trim()}
        {#if isUser}
          <UserMessageBubble content={displayContent} {contextItems} />
        {:else if rawView}
          <pre class="msg-raw selectable" aria-label="Raw Markdown">{displayContent}</pre>
        {:else}
          <MessageMarkdown content={displayContent} messageId={message.id} chatId={targetChatId} />
        {/if}
      {/if}

      {#if inlineTerminals.length > 0 && !editing}
        <div class="msg-inline-terminals">
          {#each inlineTerminals as entry (entry.sessionId)}
            <InlineTerminalCard {entry} />
          {/each}
        </div>
      {/if}

      {#if !isUser && !editing}
        <MessageDocChips {message} />
      {/if}

      {#if editedFiles.length > 0 && !editing}
        <TurnFilesBar files={editedFiles} chatId={targetChatId} messageId={message.id} />
      {/if}
    </div>

    {#if streaming}
      <div class="msg-footer">
        {@render streamingFooter?.()}
      </div>
    {:else if !editing}
      <div class="msg-footer" class:quiet={!isUser}>
        <MessageActionsBar
          bind:this={actionsBar}
          bind:menuOpen={moreOpen}
          bind:rawView
          content={displayContent}
          {isUser}
          {isLastAssistant}
          chatId={targetChatId}
          onEdit={startEdit}
          onDelete={requestDelete}
        />
        {#if !isUser && metaText}
          <span class="msg-meta" title={new Date(message.created_at).toLocaleString()}>
            {metaText}
          </span>
        {/if}
      </div>
    {/if}
  </div>
</article>
{/if}

<style>
  .msg-row {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    max-width: 100%;
    padding: 4px 0;
  }

  .msg-row.user {
    align-items: flex-end;
  }

  .msg-body {
    position: relative;
    max-width: min(760px, 100%);
    width: 100%;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .msg-content-col {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    width: 100%;
  }

  /* User rows carry no meta, so actions sit beside the bubble instead of reserving a 26px footer row. */
  .msg-row.user .msg-body {
    flex-direction: row-reverse;
    align-items: flex-end;
    justify-content: flex-start;
    gap: 6px;
  }

  .msg-row.user .msg-content-col {
    width: auto;
    max-width: min(620px, calc(100% - 96px));
    align-items: flex-end;
  }

  .msg-row.user .msg-footer {
    min-height: 0;
    flex-shrink: 0;
  }

  .msg-row.highlighted {
    border-radius: 10px;
    animation: msg-flash 1.6s var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  @keyframes msg-flash {
    0%,
    35% {
      background-color: var(--accent-soft);
      box-shadow: 0 0 0 6px var(--accent-soft);
    }
    100% {
      background-color: transparent;
      box-shadow: 0 0 0 6px transparent;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .msg-row.highlighted {
      animation: none;
      background-color: var(--accent-soft);
      box-shadow: 0 0 0 6px var(--accent-soft);
    }
  }

  .msg-row.user .msg-content-col.editing {
    width: 100%;
    max-width: 620px;
  }

  .msg-thoughts {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 2px 0 4px;
    padding: 6px 0 6px 12px;
    border-left: 2px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 12.5px;
    line-height: 1.55;
  }

  .msg-thoughts p {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .msg-raw {
    margin: 0;
    padding: 10px 12px;
    border-radius: var(--radius-md, 8px);
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .msg-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }

  .msg-row.user .msg-footer {
    justify-content: flex-end;
  }

  .msg-meta {
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  /* Hidden but still focusable; :focus-within reveals it for keyboard users. */
  .msg-footer :global(.msg-actions) {
    opacity: 0;
    transition: opacity var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  /* Assistant replies: actions + timestamp form one quiet row that appears on hover. */
  .msg-footer.quiet {
    opacity: 0;
    transition: opacity var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-footer.quiet :global(.msg-actions) {
    opacity: 1;
  }

  .msg-row.last-user :global(.msg-actions) {
    opacity: 0.6;
  }

  .msg-row:hover :global(.msg-actions),
  .msg-row:focus-within :global(.msg-actions),
  .msg-row:hover .msg-footer.quiet,
  .msg-row:focus-within .msg-footer.quiet,
  .msg-row.menu-open .msg-footer.quiet,
  .msg-row.last-row .msg-footer.quiet,
  :global(.msg-slot:last-child) > .msg-row .msg-footer.quiet {
    opacity: 1;
  }

  @media (hover: none) {
    .msg-footer :global(.msg-actions),
    .msg-footer.quiet {
      opacity: 1;
    }
  }
</style>
