<script lang="ts">
  import { onDestroy, tick, untrack, type Snippet } from 'svelte';
  import {
    Copy,
    Check,
    Pencil,
    Trash2,
    RefreshCw,
    Paperclip,
    Download,
    Ticket,
    Hash,
    GitBranch,
    FileText,
    Quote,
    MessagesSquare,
    ChevronRight,
    MessageSquareText,
    Ellipsis,
    GitCompare
  } from 'lucide-svelte';
  import ToolStepList from './ToolStepList.svelte';
  import InlineTerminalCard from './InlineTerminalCard.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { formatElapsedDuration } from '../chatStreams';
  import { extractMessageMarkdownPaths } from '../docComments';
  import {
    formatClockTime,
    handleMarkdownClickEvent,
    renderMarkdown,
    splitStreamingMarkdownBlocks,
    stripAcpActivityMarkers,
    stripMarkdownForPlainText
  } from '../markdown';
  import { registerEscapeLayer } from '../escapeStack';
  import { listenOutsideClick } from '../outsideClick';
  import { extractEditedFiles, fileBasename, isFailedStatus, summarizeToolSteps } from '../toolSteps';
  import { parseFormattedQuestionAnswers } from '../questionOptions';
  import { tokenizeSlashSkills } from '../slashSkills';
  import { store } from '../stores/app.svelte';
  import { terminalStore } from '../stores/terminal.svelte';
  import type { Attachment, ChatMarkdownFile, ChatMessage } from '../types';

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
  const CODE_COLLAPSE_LINES = 24;
  const FILES_CARD_LIMIT = 6;

  const uid = Math.random().toString(36).slice(2, 9);
  const activityId = `msg-activity-${uid}`;
  const editHintId = `msg-edit-hint-${uid}`;
  const moreMenuId = `msg-more-${uid}`;

  let rowEl = $state<HTMLElement | null>(null);
  let contentEl = $state<HTMLDivElement | null>(null);
  let editTextareaEl = $state<HTMLTextAreaElement | null>(null);
  let editBtnEl = $state<HTMLButtonElement | null>(null);
  let regenBtnEl = $state<HTMLButtonElement | null>(null);
  let regenConfirmBtnEl = $state<HTMLButtonElement | null>(null);
  let moreBtnEl = $state<HTMLButtonElement | null>(null);
  let moreMenuEl = $state<HTMLDivElement | null>(null);

  let copied = $state(false);
  let editing = $state(false);
  let editDraft = $state('');
  // null = follow the transcript detail mode; a click pins the reader's choice for this message.
  let userActivityOpen = $state<boolean | null>(null);
  let activityEverOpened = $state(false);
  let moreOpen = $state(false);
  let rawView = $state(false);
  let confirmingRegenerate = $state(false);
  let pendingDelete = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | null = null;
  let deleteToastId: string | null = null;

  const canSaveNatively = typeof window !== 'undefined' && Boolean(window.clankers?.saveAttachment);
  const revealLabel =
    typeof window !== 'undefined' && window.clankers?.platform === 'darwin'
      ? 'Show in Finder'
      : 'Show in folder';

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
  const renderedHtml = $derived(
    isUser || streaming ? '' : renderMarkdown(displayContent, { domainChips: true })
  );

  // Streaming: finished top-level blocks keep their rendered HTML (and DOM) across tokens;
  // only the growing tail re-renders. renderMarkdown strips ACP markers itself, so feed raw text.
  let streamBlockCache: { text: string; html: string }[] = [];
  const streamBlocks = $derived(
    streaming ? splitStreamingMarkdownBlocks(message.content) : { completed: [], tail: '' }
  );
  const streamCompletedHtml = $derived.by(() => {
    const next = streamBlocks.completed.map((text, i) => {
      const prev = streamBlockCache[i];
      return prev && prev.text === text ? prev : { text, html: renderMarkdown(text, { cache: false, domainChips: true }) };
    });
    streamBlockCache = next;
    return next;
  });
  const streamTailHtml = $derived(
    streaming && streamBlocks.tail ? renderMarkdown(streamBlocks.tail, { cache: false, domainChips: true }) : ''
  );
  const hasStreamText = $derived(
    streaming && (streamTailHtml.length > 0 || streamCompletedHtml.some((b) => b.html.length > 0))
  );
  const parsedQaAnswers = $derived(isUser ? parseFormattedQuestionAnswers(displayContent) : null);
  const userSegments = $derived(
    isUser && !parsedQaAnswers ? tokenizeSlashSkills(displayContent, store.skills) : []
  );
  const contextItems = $derived(message.context_items ?? []);

  function normalizeDocPath(path: string): string {
    return path.trim().replace(/\\/g, '/').replace(/^\.\//, '');
  }

  function findChatMarkdownFile(path: string): ChatMarkdownFile | null {
    const needle = normalizeDocPath(path);
    for (const file of store.chatMarkdownFiles) {
      const keys = [file.path, file.resolved_path, file.display_path].map(normalizeDocPath);
      if (keys.some((key) => key === needle || key.endsWith(`/${needle}`) || needle.endsWith(`/${key}`))) {
        return file;
      }
    }
    return null;
  }

  function sameDocPath(a: string, b: string): boolean {
    return a === b || a.endsWith(`/${b}`) || b.endsWith(`/${a}`);
  }

  // Tool calls often carry absolute paths while prose names the relative one; show one chip per file.
  const markdownChips = $derived.by(() => {
    if (isUser || (!message.content && !(message.tool_calls?.length ?? 0))) return [];
    const chips: { path: string; name: string; openComments: number; generated: boolean }[] = [];
    for (const raw of extractMessageMarkdownPaths(message)) {
      const file = findChatMarkdownFile(raw);
      const path = file?.path ?? normalizeDocPath(raw);
      const existing = chips.findIndex((chip) => sameDocPath(chip.path, path));
      if (existing !== -1) {
        if (!file && path.length > chips[existing].path.length) chips[existing].path = path;
        continue;
      }
      chips.push({
        path,
        name: fileBasename(path),
        openComments: file?.open_comment_count ?? 0,
        generated: file?.source === 'generated' || file?.source === 'modified'
      });
    }
    return chips;
  });

  const toolCalls = $derived(isUser ? [] : (message.tool_calls ?? []));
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
  const hasDisclosure = $derived(
    toolCalls.length > 0 || panelThoughts.length > 0 || planEntries.length > 0
  );
  const activityOpen = $derived(userActivityOpen ?? detailMode === 'verbose');
  // A detail-mode change (Ctrl+O) wins over an earlier manual toggle.
  $effect(() => {
    void detailMode;
    userActivityOpen = null;
  });
  $effect(() => {
    if (activityOpen) activityEverOpened = true;
  });
  const failedCount = $derived(toolCalls.filter((tc) => isFailedStatus(tc.status)).length);
  // The turn starts at the preceding user message; assistant created_at is when it was saved.
  const workedDuration = $derived.by(() => {
    if (!hasActivity || streaming || !turnStartedAt) return null;
    const ms = Date.parse(message.created_at) - Date.parse(turnStartedAt);
    if (!Number.isFinite(ms) || ms <= 0 || ms > 24 * 60 * 60 * 1000) return null;
    return formatElapsedDuration(ms);
  });
  const activitySummary = $derived.by(() => {
    const lead = streaming ? 'Working' : workedDuration ? `Worked ${workedDuration}` : 'Worked';
    const parts: string[] = [lead];
    const steps = summarizeToolSteps(toolCalls);
    if (steps) parts.push(steps);
    if (toolCalls.length === 0 && panelThoughts.length > 0) parts.push('thoughts');
    if (planEntries.length > 0) {
      parts.push(`${planEntries.length}-step plan`);
    }
    return parts.join(' · ');
  });

  const editedFiles = $derived(streaming || isUser ? [] : extractEditedFiles(toolCalls));
  const filesChangedLabel = $derived(
    `${editedFiles.length} ${editedFiles.length === 1 ? 'file' : 'files'} changed`
  );
  const editedTotals = $derived.by(() => {
    let added: number | null = null;
    let removed: number | null = null;
    for (const f of editedFiles) {
      if (f.added !== null) added = (added ?? 0) + f.added;
      if (f.removed !== null) removed = (removed ?? 0) + f.removed;
    }
    return { added, removed };
  });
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

  function getSideChatId(metadata: unknown): string | null {
    if (!metadata || typeof metadata !== 'object') return null;
    const id = (metadata as Record<string, unknown>).side_chat_id;
    return typeof id === 'string' && id.trim().length > 0 ? id : null;
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }

  function statusClass(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done' || s === 'ok') return 'ok';
    if (isFailedStatus(s) || s === 'cancelled') return 'err';
    return 'pending';
  }

  function planStatusSymbol(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done') return '✓';
    if (s === 'in_progress' || s === 'running') return '◐';
    return '○';
  }

  async function writeClipboard(text: string): Promise<boolean> {
    try {
      if (window.clankers?.copyText) {
        await window.clankers.copyText(text);
      } else {
        await navigator.clipboard.writeText(text);
      }
      return true;
    } catch (e: unknown) {
      const reason = e instanceof Error && e.message ? `: ${e.message}` : '';
      store.showToast(`Couldn't copy to clipboard${reason}`, { variant: 'error' });
      return false;
    }
  }

  async function copyContent() {
    if (!(await writeClipboard(displayContent))) return;
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  async function startEdit() {
    editDraft = message.content;
    editing = true;
    await tick();
    if (editTextareaEl) {
      editTextareaEl.focus();
      const end = editTextareaEl.value.length;
      editTextareaEl.setSelectionRange(end, end);
    }
  }

  async function closeEdit() {
    editing = false;
    await tick();
    (editBtnEl ?? moreBtnEl)?.focus();
  }

  async function saveEdit() {
    const trimmed = editDraft.trim();
    if (!trimmed) return;
    await store.editMessage(message.id, trimmed);
    await closeEdit();
  }

  async function askRegenerate() {
    confirmingRegenerate = true;
    await tick();
    regenConfirmBtnEl?.focus();
  }

  async function cancelRegenerate() {
    confirmingRegenerate = false;
    await tick();
    regenBtnEl?.focus();
  }

  function confirmRegenerate() {
    confirmingRegenerate = false;
    // The row is replaced by the new answer, so park focus on the composer.
    window.dispatchEvent(new CustomEvent('clankers:focus-composer'));
    void store.regenerateChat(targetChatId);
  }

  function reviewTurn() {
    void store.openDiffForTurn(
      targetChatId,
      message.id,
      editedFiles.map((f) => f.path),
      filesChangedLabel
    );
  }

  function openGuide() {
    void store.openChangeGuide(targetChatId);
  }

  function openSideChat() {
    void store.startEmptySideChat(targetChatId || undefined);
  }

  function menuItems(): HTMLElement[] {
    return Array.from(moreMenuEl?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? []);
  }

  async function openMore(focusIndex: number) {
    moreOpen = true;
    await tick();
    const items = menuItems();
    items[(focusIndex + items.length) % items.length]?.focus();
  }

  function closeMore(restoreFocus: boolean) {
    moreOpen = false;
    if (restoreFocus) moreBtnEl?.focus();
  }

  function handleMoreButtonKeydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      void openMore(e.key === 'ArrowDown' ? 0 : -1);
    }
  }

  function handleMenuKeydown(e: KeyboardEvent) {
    const items = menuItems();
    const idx = items.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const step = e.key === 'ArrowDown' ? 1 : -1;
      items[(idx + step + items.length) % items.length]?.focus();
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      items[e.key === 'Home' ? 0 : items.length - 1]?.focus();
    } else if (e.key === 'Tab') {
      closeMore(false);
    }
  }

  function runMenuAction(action: () => void | Promise<void>) {
    closeMore(true);
    void action();
  }

  async function copyPlainText() {
    if (!(await writeClipboard(stripMarkdownForPlainText(displayContent)))) return;
    store.showToast('Copied as plain text', { variant: 'success' });
  }

  $effect(() => {
    if (!moreOpen) return;
    return listenOutsideClick(() => [moreMenuEl, moreBtnEl], () => closeMore(false));
  });

  // Escape closes the menu wherever focus sits, instead of falling through to App's drawer handler.
  $effect(() => {
    if (!moreOpen) return;
    return untrack(() => registerEscapeLayer(moreMenuId, () => closeMore(true)));
  });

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

  async function saveAttachment(att: Attachment) {
    const save = window.clankers?.saveAttachment;
    if (!save) return;
    const name = att.original_name || att.filename;
    try {
      // Main process fetches with the session token, so `?token=` never reaches an external browser.
      const res = await save({ url: att.url, filename: name });
      if (res.saved && res.path) {
        const savedPath = res.path;
        const reveal = window.clankers?.showItemInFolder;
        store.showToast(`Saved ${name}`, {
          variant: 'success',
          ...(reveal
            ? { actionLabel: revealLabel, onAction: () => void reveal(savedPath) }
            : {})
        });
      } else if (!res.canceled) {
        store.showErrorToast(res.error ? `Couldn't save ${name}: ${res.error}` : `Couldn't save ${name}`);
      }
    } catch (e: unknown) {
      const reason = e instanceof Error && e.message ? `: ${e.message}` : '';
      store.showErrorToast(`Couldn't save ${name}${reason}`);
    }
  }

  function codeLineCount(pre: HTMLElement): number {
    const text = pre.textContent ?? '';
    return text.endsWith('\n') ? text.split('\n').length - 1 : text.split('\n').length;
  }

  // Long code blocks collapse to ~24 lines behind a "Show all" toggle; re-applied whenever {@html} re-renders.
  $effect(() => {
    void renderedHtml;
    const root = contentEl;
    if (!root) return;
    for (const block of root.querySelectorAll<HTMLElement>('.code-block')) {
      if (block.dataset.collapsible) continue;
      const pre = block.querySelector<HTMLElement>('pre');
      if (!pre) continue;
      const lines = codeLineCount(pre);
      if (lines <= CODE_COLLAPSE_LINES) continue;
      block.dataset.collapsible = 'true';
      block.classList.add('is-collapsed');
      const toggle = document.createElement('button');
      toggle.type = 'button';
      toggle.className = 'code-expand-btn';
      toggle.dataset.lines = String(lines);
      toggle.setAttribute('aria-expanded', 'false');
      toggle.textContent = `Show all ${lines} lines`;
      block.appendChild(toggle);
    }
  });

  function toggleCodeCollapse(btn: HTMLButtonElement) {
    const block = btn.closest<HTMLElement>('.code-block');
    if (!block) return;
    const collapsed = block.classList.toggle('is-collapsed');
    btn.setAttribute('aria-expanded', String(!collapsed));
    btn.textContent = collapsed ? `Show all ${btn.dataset.lines ?? ''} lines` : 'Show less';
    if (collapsed) block.scrollIntoView({ block: 'nearest' });
  }

  const inlineTerminals = $derived(
    isUser ? [] : terminalStore.inlineEntriesForMessage(message.id)
  );

  function handleMarkdownClick(e: MouseEvent) {
    const expandBtn = (e.target as HTMLElement | null)?.closest<HTMLButtonElement>('.code-expand-btn');
    if (expandBtn) {
      e.stopPropagation();
      toggleCodeCollapse(expandBtn);
      return;
    }
    handleMarkdownClickEvent(e, {
      onOpenFile: (filePath, lineStart, lineEnd) =>
        void store.openDocFile(filePath, lineStart, lineEnd),
      onRunCode: (code, btnEl) => {
        const blocks = Array.from(contentEl?.querySelectorAll<HTMLElement>('.code-block') ?? []);
        const blockEl = btnEl.closest<HTMLElement>('.code-block');
        const blockIndex = blockEl ? Math.max(0, blocks.indexOf(blockEl)) : 0;
        void terminalStore.runInlineCommand({
          messageId: message.id,
          blockIndex,
          code,
          chatId: targetChatId || null
        });
      },
      onCopyCode: async (code) => {
        const ok = await writeClipboard(code);
        if (ok) store.showToast('Code copied', { variant: 'success' });
        return ok;
      },
      onOpenUrl: (url) => {
        if (window.clankers?.openExternal) {
          void window.clankers.openExternal(url);
        } else {
          window.open(url, '_blank', 'noopener,noreferrer');
        }
      }
    });
  }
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
    <div class="msg-content-col">
      {#if hasActivity && streaming}
        <!-- Live tally holds the slot the final "Worked …" disclosure will occupy. -->
        <div class="msg-activity">
          <span class="msg-activity-trigger live">
            <ChevronRight size={12} class="activity-chevron" aria-hidden="true" />
            <span class="msg-activity-summary">{activitySummary}</span>
            {#if failedCount > 0}
              <span class="msg-activity-failed">{failedCount} failed</span>
            {/if}
          </span>
        </div>
      {:else if hasDisclosure}
        <div class="msg-activity">
          <button
            type="button"
            class="msg-activity-trigger"
            class:expanded={activityOpen}
            aria-expanded={activityOpen}
            aria-controls={activityId}
            onclick={() => (userActivityOpen = !activityOpen)}
          >
            <ChevronRight size={12} class="activity-chevron" aria-hidden="true" />
            <span class="msg-activity-summary">{activitySummary}</span>
            {#if failedCount > 0}
              <span class="msg-activity-failed">{failedCount} failed</span>
            {/if}
          </button>
          <!-- Mounted on first open, then kept so collapsing animates too. -->
          <div class="disclosure" class:open={activityOpen}>
            <div class="disclosure-inner" inert={!activityOpen}>
              <div id={activityId} class="msg-activity-panel" role="region" aria-label="Turn activity">
                <!-- Mount in the same commit as `.open` so the first expand animates from 0fr. -->
                {#if activityOpen || activityEverOpened}
                  {#if planEntries.length > 0}
                    <ol class="activity-plan" aria-label="Plan">
                      {#each planEntries as entry, i (i)}
                        <li class={`activity-plan-item ${statusClass(entry.status)}`}>
                          <span class="activity-plan-mark" aria-hidden="true">{planStatusSymbol(entry.status)}</span>
                          <span>{entry.content}</span>
                          <span class="sr-only">({entry.status.replace(/_/g, ' ')})</span>
                        </li>
                      {/each}
                    </ol>
                  {/if}

                  {#if toolCalls.length > 0}
                    <ToolStepList {toolCalls} defaultOpen={detailMode === 'verbose'} />
                  {/if}

                  {#if panelThoughts.length > 0}
                    <div class="activity-thoughts selectable">
                      {#each panelThoughts as thought, i (i)}
                        <p class="activity-thought">{thought}</p>
                      {/each}
                    </div>
                  {/if}
                {/if}
              </div>
            </div>
          </div>
        </div>
      {/if}

      {#if inlineThoughts.length > 0}
        <div class="msg-thoughts selectable" role="note" aria-label="Agent thoughts">
          {#each inlineThoughts as thought, i (i)}
            <p>{thought}</p>
          {/each}
        </div>
      {/if}

      {#if contextItems.length > 0}
        <div class="msg-ctx-pills" role="group" aria-label="Attached context">
          {#each contextItems as ctx (ctx.id)}
            {@const linkedSideChatId = ctx.kind === 'side_chat' ? getSideChatId(ctx.metadata) : null}
            {#if ctx.kind === 'doc_comments' && ctx.ref_id}
              <button
                type="button"
                class="msg-ctx-pill clickable doc-comments-pill"
                title={ctx.snippet || ctx.title}
                aria-label={`Open document with comments: ${ctx.title}`}
                onclick={() => void store.openDocFile(ctx.ref_id)}
              >
                <MessageSquareText size={11} aria-hidden="true" />
                <span>{ctx.title}</span>
              </button>
            {:else if linkedSideChatId}
              <button
                type="button"
                class="msg-ctx-pill clickable side-chat-pill"
                title={ctx.snippet || ctx.title}
                aria-label={`Open side chat: ${ctx.title}`}
                onclick={() => void store.openSideChat(linkedSideChatId)}
              >
                <MessagesSquare size={11} />
                <span>{ctx.title}</span>
              </button>
            {:else}
              <span
                class="msg-ctx-pill"
                class:quote-pill={ctx.kind === 'quote'}
                class:side-chat-pill={ctx.kind === 'side_chat'}
                title={ctx.snippet || ctx.title}
              >
                {#if ctx.kind === 'linear'}
                  <Ticket size={11} />
                {:else if ctx.kind === 'slack'}
                  <Hash size={11} />
                {:else if ctx.kind === 'diff'}
                  <GitBranch size={11} />
                {:else if ctx.kind === 'quote'}
                  <Quote size={11} />
                {:else if ctx.kind === 'side_chat'}
                  <MessagesSquare size={11} />
                {:else}
                  <FileText size={11} />
                {/if}
                <span>{ctx.title}</span>
              </span>
            {/if}
          {/each}
        </div>
      {/if}

      {#if message.attachments.length > 0}
        <div class="msg-attachments">
          {#each message.attachments as att (att.id)}
            {#if att.is_image}
              <button
                type="button"
                class="att-image-btn"
                onclick={() => (store.lightboxAttachment = att)}
                aria-label={`Preview ${att.original_name}`}
              >
                <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} loading="lazy" />
              </button>
            {:else if canSaveNatively}
              <button
                type="button"
                class="att-file-pill"
                onclick={() => void saveAttachment(att)}
                aria-label={`Save ${att.original_name} (${formatBytes(att.size)})`}
              >
                <Paperclip size={13} aria-hidden="true" />
                <span class="att-file-name">{att.original_name}</span>
                <span class="att-file-size">{formatBytes(att.size)}</span>
                <Download size={12} aria-hidden="true" />
              </button>
            {:else}
              <a
                class="att-file-pill"
                href={resolveAttachmentUrl(att.url)}
                download={att.original_name}
                rel="noopener noreferrer"
              >
                <Paperclip size={13} aria-hidden="true" />
                <span class="att-file-name">{att.original_name}</span>
                <span class="att-file-size">{formatBytes(att.size)}</span>
                <Download size={12} aria-hidden="true" />
              </a>
            {/if}
          {/each}
        </div>
      {/if}

      {#if editing}
        <div class="edit-box">
          <textarea
            bind:this={editTextareaEl}
            class="edit-textarea"
            bind:value={editDraft}
            rows={3}
            aria-label="Edit message"
            aria-describedby={editHintId}
            onkeydown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                e.preventDefault();
                void saveEdit();
              } else if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                void closeEdit();
              }
            }}
          ></textarea>
          <div class="edit-footer">
            <span id={editHintId} class="edit-hint">
              Updates history only, doesn't re-run · ⌘⏎ save · Esc cancel
            </span>
            <div class="edit-actions">
              <button type="button" class="btn btn-secondary" onclick={() => void closeEdit()}>
                Cancel
              </button>
              <button
                type="button"
                class="btn btn-primary"
                disabled={!editDraft.trim()}
                onclick={() => void saveEdit()}
              >
                Save
              </button>
            </div>
          </div>
        </div>
      {:else if streaming}
        {#if hasStreamText}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="md-content assistant-content selectable" onclick={handleMarkdownClick}>
            {#each streamCompletedHtml as block, idx (idx)}{@html block.html}{/each}{@html streamTailHtml}
          </div>
        {/if}
      {:else if displayContent.trim()}
        {#if isUser}
          {#if parsedQaAnswers}
            <div
              class="user-bubble qa-bubble selectable"
              class:single={parsedQaAnswers.length === 1}
              role="list"
              aria-label="Submitted answers"
            >
              {#each parsedQaAnswers as item (item.index)}
                <div class="qa-item" role="listitem">
                  <div class="qa-question">
                    {#if parsedQaAnswers.length > 1}
                      <span class="qa-num" aria-hidden="true">{item.index}</span>
                    {/if}
                    <span class="qa-question-text">{item.question}</span>
                  </div>
                  <div class="qa-answer">
                    <Check size={13} class="qa-check" aria-hidden="true" />
                    <span class="qa-answer-text">{item.answer}</span>
                  </div>
                </div>
              {/each}
            </div>
          {:else}
            <div class="user-bubble selectable">{#each userSegments as seg}{#if seg.skill}<span
                  class="skill-token"
                  title={seg.skill.description || `Skill: /${seg.skill.name}`}
                >{seg.text}</span>{:else}{seg.text}{/if}{/each}</div>
          {/if}
        {:else if rawView}
          <pre class="msg-raw selectable" aria-label="Raw Markdown">{displayContent}</pre>
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            bind:this={contentEl}
            class="md-content assistant-content selectable"
            onclick={handleMarkdownClick}
          >
            {@html renderedHtml}
          </div>
        {/if}
      {/if}

      {#if inlineTerminals.length > 0 && !editing}
        <div class="msg-inline-terminals">
          {#each inlineTerminals as entry (entry.sessionId)}
            <InlineTerminalCard {entry} />
          {/each}
        </div>
      {/if}

      {#if markdownChips.length > 0 && !editing}
        <div class="msg-doc-chips" role="list" aria-label="Markdown documents in this message">
          {#each markdownChips as chip (chip.path)}
            <div role="listitem">
              <button
                type="button"
                class="msg-doc-chip"
                class:generated={chip.generated}
                title={chip.path}
                aria-label={`Open ${chip.name} in document viewer${chip.openComments > 0 ? ` (${chip.openComments} open ${chip.openComments === 1 ? 'comment' : 'comments'})` : ''}`}
                onclick={() => void store.openDocFile(chip.path)}
              >
                <FileText size={12} aria-hidden="true" />
                <span class="msg-doc-chip-name">{chip.name}</span>
                {#if chip.openComments > 0}
                  <span class="msg-doc-chip-badge" aria-hidden="true">{chip.openComments}</span>
                {/if}
              </button>
            </div>
          {/each}
        </div>
      {/if}

      {#if editedFiles.length > 0 && !editing}
        <section class="turn-files" aria-label={filesChangedLabel}>
          <div class="turn-files-head">
            <GitCompare size={13} aria-hidden="true" />
            <span class="turn-files-title">{filesChangedLabel}</span>
            {#if editedTotals.added !== null || editedTotals.removed !== null}
              <span class="turn-files-totals">
                {#if editedTotals.added !== null}<span class="stat-add">+{editedTotals.added}</span>{/if}
                {#if editedTotals.removed !== null}<span class="stat-del">−{editedTotals.removed}</span>{/if}
              </span>
            {/if}
            <div class="turn-files-actions">
              <button
                type="button"
                class="turn-files-review"
                aria-label={`Open change guide for ${filesChangedLabel}`}
                onclick={openGuide}
              >
                Guide
              </button>
              <button
                type="button"
                class="turn-files-review"
                aria-label={`Review ${filesChangedLabel} in this turn`}
                onclick={reviewTurn}
              >
                Review
              </button>
            </div>
          </div>
          <ul class="turn-files-list">
            {#each editedFiles.slice(0, FILES_CARD_LIMIT) as file (file.path)}
              <li class="turn-file" title={file.path}>
                <span class="turn-file-name">{fileBasename(file.path)}</span>
                <span class="turn-file-stats">
                  {#if file.added !== null}<span class="stat-add">+{file.added}</span>{/if}
                  {#if file.removed !== null}<span class="stat-del">−{file.removed}</span>{/if}
                </span>
              </li>
            {/each}
            {#if editedFiles.length > FILES_CARD_LIMIT}
              <li class="turn-file more">+{editedFiles.length - FILES_CARD_LIMIT} more</li>
            {/if}
          </ul>
        </section>
      {/if}
    </div>

    {#if streaming}
      <div class="msg-footer">
        {@render streamingFooter?.()}
      </div>
    {:else if !editing}
      <div class="msg-footer" class:quiet={!isUser}>
        {#if confirmingRegenerate}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <div
            class="msg-confirm"
            role="group"
            aria-label="Confirm regenerate"
            onkeydown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                void cancelRegenerate();
              }
            }}
          >
            <span class="msg-confirm-text">Replace this answer?</span>
            <button
              bind:this={regenConfirmBtnEl}
              type="button"
              class="btn btn-primary msg-confirm-btn"
              onclick={confirmRegenerate}
            >
              Regenerate
            </button>
            <button
              type="button"
              class="btn btn-ghost msg-confirm-btn"
              onclick={() => void cancelRegenerate()}
            >
              Cancel
            </button>
          </div>
        {:else}
          <div class="msg-actions" role="group" aria-label="Message actions">
            <button
              type="button"
              class="act-btn"
              onclick={() => void copyContent()}
              title={copied ? 'Copied' : 'Copy'}
              aria-label={copied ? 'Message copied' : 'Copy message'}
            >
              {#if copied}
                <Check size={13} aria-hidden="true" />
              {:else}
                <Copy size={13} aria-hidden="true" />
              {/if}
            </button>

            {#if isUser}
              <button
                bind:this={editBtnEl}
                type="button"
                class="act-btn"
                onclick={() => void startEdit()}
                title="Edit"
                aria-label="Edit message"
              >
                <Pencil size={13} aria-hidden="true" />
              </button>
              <button
                type="button"
                class="act-btn danger"
                onclick={() => void requestDelete()}
                title="Delete (undo for 5s)"
                aria-label="Delete message"
              >
                <Trash2 size={13} aria-hidden="true" />
              </button>
            {:else}
              {#if isLastAssistant && !store.isChatStreaming(targetChatId)}
                <button
                  bind:this={regenBtnEl}
                  type="button"
                  class="act-btn"
                  onclick={() => void askRegenerate()}
                  title="Regenerate"
                  aria-label="Regenerate response"
                >
                  <RefreshCw size={13} aria-hidden="true" />
                </button>
              {/if}

              <button
                type="button"
                class="act-btn"
                onclick={openSideChat}
                title="Side chat"
                aria-label="Open a side chat"
              >
                <MessagesSquare size={13} aria-hidden="true" />
              </button>

              <div class="more-wrap">
                <button
                  bind:this={moreBtnEl}
                  type="button"
                  class="act-btn more-btn"
                  aria-haspopup="menu"
                  aria-expanded={moreOpen}
                  aria-controls={moreOpen ? moreMenuId : undefined}
                  title="More"
                  aria-label="More message actions"
                  onclick={() => (moreOpen ? closeMore(false) : void openMore(0))}
                  onkeydown={handleMoreButtonKeydown}
                >
                  <Ellipsis size={13} aria-hidden="true" />
                </button>
                {#if moreOpen}
                  <div
                    bind:this={moreMenuEl}
                    id={moreMenuId}
                    class="more-menu"
                    role="menu"
                    tabindex="-1"
                    aria-label="More message actions"
                    onkeydown={handleMenuKeydown}
                  >
                    <button type="button" role="menuitem" tabindex="-1" class="more-item" onclick={() => runMenuAction(startEdit)}>
                      <Pencil size={13} aria-hidden="true" />
                      Edit
                    </button>
                    <button type="button" role="menuitem" tabindex="-1" class="more-item" onclick={() => runMenuAction(copyPlainText)}>
                      <FileText size={13} aria-hidden="true" />
                      Copy as plain text
                    </button>
                    <button
                      type="button"
                      role="menuitem"
                      tabindex="-1"
                      class="more-item"
                      onclick={() =>
                        runMenuAction(() => {
                          rawView = !rawView;
                        })}
                    >
                      <Hash size={13} aria-hidden="true" />
                      {rawView ? 'Show formatted' : 'Show raw Markdown'}
                    </button>
                    <button
                      type="button"
                      role="menuitem"
                      tabindex="-1"
                      class="more-item danger"
                      onclick={() => {
                        moreOpen = false;
                        void requestDelete();
                      }}
                    >
                      <Trash2 size={13} aria-hidden="true" />
                      Delete
                    </button>
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        {/if}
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

  .msg-row.user .msg-content-col:has(.edit-box) {
    width: 100%;
    max-width: 620px;
  }

  .msg-ctx-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }

  .msg-ctx-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-size: 11px;
    font-weight: 500;
    max-width: 100%;
  }

  .msg-ctx-pill span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .msg-ctx-pill.clickable {
    cursor: pointer;
    font-family: inherit;
    transition: background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)), filter var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-ctx-pill.clickable:hover {
    filter: brightness(1.1);
  }

  .msg-doc-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }

  .msg-doc-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 280px;
    height: 26px;
    padding: 0 10px 0 8px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-secondary);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
  }

  .msg-doc-chip.generated {
    color: var(--text-primary);
  }

  .msg-doc-chip :global(svg) {
    flex-shrink: 0;
    color: var(--accent-text);
  }

  .msg-doc-chip:hover {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .msg-doc-chip:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .msg-doc-chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .msg-doc-chip-badge {
    min-width: 16px;
    height: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-color);
    color: var(--text-on-accent);
    font-size: 10px;
    font-weight: 600;
    line-height: 16px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .msg-ctx-pill.clickable:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    padding: 7px 12px;
    border-radius: 12px;
    font-size: 14px;
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
    overflow-wrap: anywhere;
    max-width: 100%;
  }

  .user-bubble.qa-bubble {
    white-space: normal;
    padding: 10px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .qa-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .qa-item + .qa-item {
    padding-top: 10px;
    border-top: 1px solid var(--border-subtle);
  }

  .qa-question {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    font-size: 12px;
    line-height: 1.4;
    color: var(--text-secondary);
  }

  .qa-num {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 4px;
    margin-top: 1px;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 10.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    flex-shrink: 0;
  }

  .qa-question-text {
    word-break: break-word;
    overflow-wrap: anywhere;
  }

  .qa-answer {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    padding-left: 24px;
    font-size: 13.5px;
    font-weight: 500;
    line-height: 1.45;
    color: var(--text-strong);
  }

  .user-bubble.qa-bubble.single .qa-answer {
    padding-left: 0;
  }

  .qa-answer :global(.qa-check) {
    color: var(--accent-text);
    flex-shrink: 0;
    margin-top: 3px;
  }

  .qa-answer-text {
    white-space: pre-wrap;
    word-break: break-word;
    overflow-wrap: anywhere;
  }

  .skill-token {
    color: var(--skill-blue);
    font-weight: 500;
  }

  /* Rich-markdown rules below are global so ChatView's live streaming text renders identically. */
  .assistant-content {
    min-width: 0;
    max-width: 100%;
    overflow-wrap: anywhere;
    font-size: 14px;
    line-height: 1.62;
    color: var(--text-primary);
  }

  :global(.assistant-content) :global(p) {
    margin: 0 0 10px;
  }

  :global(.assistant-content) :global(p:last-child) {
    margin-bottom: 0;
  }

  :global(.assistant-content) :global(:is(h2, h3)) {
    margin-top: 18px;
    margin-bottom: 6px;
  }

  :global(.assistant-content) :global(:is(h1, h2, h3):first-child) {
    margin-top: 0;
  }

  :global(.assistant-content) :global(:is(ul, ol)) {
    margin: 0 0 10px;
    padding-left: 20px;
  }

  :global(.assistant-content) :global(li + li) {
    margin-top: 4px;
  }

  :global(.assistant-content) :global(:is(.code-block, blockquote, .md-table-wrap)) {
    margin: 4px 0 12px;
  }

  :global(.assistant-content) :global(.code-block:last-child),
  :global(.assistant-content) :global(.md-table-wrap:last-child),
  :global(.assistant-content) :global(blockquote:last-child) {
    margin-bottom: 0;
  }

  :global(.assistant-content) :global(.code-header) {
    min-height: 30px;
    padding: 3px 6px 3px 10px;
  }

  :global(.assistant-content) :global(.code-lang) {
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    font-size: 10.5px;
  }

  :global(.assistant-content) :global(.code-copy-btn) {
    min-height: 24px;
    padding: 2px 10px;
    border: 1px solid transparent;
    font-family: inherit;
  }

  :global(.assistant-content) :global(.code-copy-btn.copied) {
    color: var(--success);
  }

  :global(.assistant-content) :global(.code-copy-btn.copy-failed) {
    color: var(--danger);
  }

  :global(.assistant-content) :global(pre) {
    padding: 10px 12px;
  }

  :global(.assistant-content) :global(pre code) {
    font-size: 12.5px;
    line-height: 1.55;
  }

  /* ~24 lines (12.5px × 1.55) + pre padding; MessageItem adds the toggle when a block exceeds it. */
  :global(.assistant-content) :global(.code-block.is-collapsed pre) {
    max-height: calc(24 * 12.5px * 1.55 + 20px);
    overflow-y: hidden;
    -webkit-mask-image: linear-gradient(to bottom, #000 78%, transparent);
    mask-image: linear-gradient(to bottom, #000 78%, transparent);
  }

  :global(.assistant-content) :global(.code-expand-btn) {
    display: block;
    width: 100%;
    min-height: 28px;
    padding: 4px 10px;
    border: none;
    border-top: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--accent-text);
    font-family: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  :global(.assistant-content) :global(.code-expand-btn:hover) {
    background: var(--bg-surface-hover);
  }

  :global(.assistant-content) :global(.code-expand-btn:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  :global(.assistant-content) :global(.md-table-wrap) {
    max-width: 100%;
    overflow-x: auto;
  }

  :global(.assistant-content) :global(.md-table-wrap table) {
    margin: 0;
    table-layout: auto;
  }

  :global(.assistant-content) :global(blockquote) {
    padding: 6px 12px;
    border-left-color: var(--border-strong, var(--border-medium));
  }

  :global(.assistant-content) :global(a[data-md-link]) {
    text-decoration: underline;
    text-decoration-color: color-mix(in srgb, var(--accent-text) 40%, transparent);
    text-underline-offset: 2px;
  }

  /* Source links read as quiet grey domain chips; the full URL lives in href/title. */
  :global(.assistant-content) :global(a.md-domain-chip) {
    display: inline-flex;
    align-items: center;
    max-width: 22ch;
    padding: 0 6px;
    margin: 0 1px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
    font-size: 11.5px;
    line-height: 18px;
    vertical-align: 1px;
    text-decoration: none;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  :global(.assistant-content) :global(a.md-domain-chip:hover) {
    color: var(--text-primary);
    background: var(--border-subtle);
  }

  :global(.assistant-content) :global(a.md-domain-chip:focus-visible) {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  :global(.assistant-content) :global(.md-diff-add) {
    color: var(--success);
  }

  :global(.assistant-content) :global(.md-diff-del) {
    color: var(--danger);
  }

  :global(.assistant-content) :global(.md-diff-hunk) {
    color: var(--accent-text);
  }

  :global(.assistant-content) :global(:is(.hljs-keyword, .hljs-selector-tag, .hljs-literal, .hljs-section)) {
    color: #569cd6;
  }

  :global(.assistant-content) :global(:is(.hljs-string, .hljs-regexp, .hljs-addition, .hljs-attribute)) {
    color: #ce9178;
  }

  :global(.assistant-content) :global(:is(.hljs-number, .hljs-symbol, .hljs-bullet)) {
    color: #b5cea8;
  }

  :global(.assistant-content) :global(:is(.hljs-comment, .hljs-quote)) {
    color: #6a9955;
    font-style: italic;
  }

  :global(.assistant-content) :global(:is(.hljs-title, .hljs-title.function_, .hljs-function)) {
    color: #dcdcaa;
  }

  :global(.assistant-content) :global(:is(.hljs-type, .hljs-built_in, .hljs-class, .hljs-title.class_)) {
    color: #4ec9b0;
  }

  :global(.assistant-content) :global(:is(.hljs-variable, .hljs-attr, .hljs-params, .hljs-property)) {
    color: #9cdcfe;
  }

  :global(.assistant-content) :global(:is(.hljs-meta, .hljs-doctag, .hljs-tag, .hljs-name)) {
    color: #c586c0;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-keyword, .hljs-selector-tag, .hljs-literal, .hljs-section)) {
    color: #cf222e;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-string, .hljs-regexp, .hljs-addition, .hljs-attribute)) {
    color: #0a3069;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-number, .hljs-symbol, .hljs-bullet)) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-comment, .hljs-quote)) {
    color: #6e7781;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-title, .hljs-title.function_, .hljs-function)) {
    color: #8250df;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-type, .hljs-built_in, .hljs-class, .hljs-title.class_)) {
    color: #953800;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-variable, .hljs-attr, .hljs-params, .hljs-property)) {
    color: #0550ae;
  }

  :global(:root[data-theme='light']) :global(.assistant-content) :global(:is(.hljs-meta, .hljs-doctag, .hljs-tag, .hljs-name)) {
    color: #116329;
  }

  /* Activity disclosure (mirrors StreamingStatusRow's live panel so finished turns read the same). */
  .msg-activity {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    /* No gap: the collapsed disclosure stays in flow, so spacing lives inside it. */
    gap: 0;
    min-width: 0;
    max-width: 100%;
  }

  .msg-activity-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    min-height: 24px;
    padding: 2px 6px 2px 2px;
    border: none;
    border-radius: 6px;
    background: transparent;
    font-family: inherit;
    font-size: 12.5px;
    line-height: 1.4;
    color: var(--text-secondary);
    cursor: pointer;
    text-align: left;
  }

  .msg-activity-trigger:not(.live):hover {
    color: var(--text-primary);
    background: var(--bg-surface-hover);
  }

  .msg-activity-trigger.live {
    cursor: default;
  }

  .msg-activity-trigger.live :global(.activity-chevron) {
    opacity: 0.4;
  }

  .msg-activity-trigger :global(.activity-chevron) {
    flex-shrink: 0;
    transition: transform var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-activity-trigger.expanded :global(.activity-chevron) {
    transform: rotate(90deg);
  }

  .msg-activity-summary {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .msg-activity-failed {
    flex-shrink: 0;
    padding: 0 7px;
    border-radius: 999px;
    background: color-mix(in srgb, var(--danger) 16%, transparent);
    color: var(--danger);
    font-size: 11px;
    font-weight: 600;
    line-height: 18px;
  }

  .disclosure {
    align-self: stretch;
    display: grid;
    grid-template-rows: 0fr;
    min-width: 0;
    transition: grid-template-rows var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .disclosure.open {
    grid-template-rows: 1fr;
  }

  .disclosure-inner {
    min-height: 0;
    min-width: 0;
    overflow: hidden;
    opacity: 0;
    transition: opacity var(--dur-slow, 280ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .disclosure.open .disclosure-inner {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .disclosure,
    .disclosure-inner,
    .msg-activity-trigger :global(.activity-chevron) {
      transition: none;
    }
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

  .msg-activity-panel {
    min-width: 0;
    max-width: 100%;
    margin: 6px 0 0 7px;
    padding: 4px 0 4px 12px;
    border-left: 1.5px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .activity-plan {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  .activity-plan-item {
    display: flex;
    gap: 6px;
    align-items: baseline;
  }

  .activity-plan-item.ok {
    color: var(--text-muted);
  }

  .activity-plan-item.ok .activity-plan-mark {
    color: var(--success);
  }

  .activity-plan-mark {
    flex-shrink: 0;
    width: 12px;
    text-align: center;
    font-family: var(--font-mono);
  }

  .activity-thoughts {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
    color: var(--text-secondary);
    font-size: 12px;
    line-height: 1.5;
  }

  .activity-thought {
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .msg-attachments {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .att-image-btn {
    padding: 0;
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    overflow: hidden;
    background: var(--bg-surface);
    cursor: pointer;
    max-width: 240px;
    max-height: 180px;
  }

  .att-image-btn img {
    display: block;
    max-width: 240px;
    max-height: 180px;
    object-fit: cover;
  }

  .att-file-pill {
    font-family: inherit;
    cursor: pointer;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12px;
    text-decoration: none;
  }

  .att-file-pill:hover {
    background: var(--bg-surface-hover);
  }

  .att-file-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .att-file-name {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .att-file-size {
    color: var(--text-muted);
    font-size: 11px;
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
  .msg-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  /* Assistant replies: actions + timestamp form one quiet row that appears on hover. */
  .msg-footer.quiet {
    opacity: 0;
    transition: opacity var(--dur-fast, 100ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .msg-footer.quiet .msg-actions {
    opacity: 1;
  }

  .msg-row.last-user .msg-actions {
    opacity: 0.6;
  }

  .msg-row:hover .msg-actions,
  .msg-row:focus-within .msg-actions,
  .msg-row:hover .msg-footer.quiet,
  .msg-row:focus-within .msg-footer.quiet,
  .msg-row.menu-open .msg-footer.quiet,
  .msg-row.last-row .msg-footer.quiet,
  :global(.msg-slot:last-child) > .msg-row .msg-footer.quiet {
    opacity: 1;
  }

  @media (hover: none) {
    .msg-actions,
    .msg-footer.quiet {
      opacity: 1;
    }
  }

  .more-wrap {
    position: relative;
    display: inline-flex;
  }

  .more-menu {
    position: absolute;
    bottom: calc(100% + 4px);
    left: 0;
    z-index: 20;
    min-width: 180px;
    padding: 4px;
    border-radius: var(--radius-lg, 10px);
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.18);
    display: flex;
    flex-direction: column;
  }

  .more-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 28px;
    padding: 4px 8px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-primary);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
  }

  .more-item :global(svg) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .more-item:hover,
  .more-item:focus-visible {
    background: var(--bg-surface-hover);
    outline: none;
  }

  .more-item.danger,
  .more-item.danger :global(svg) {
    color: var(--danger);
  }

  .turn-files {
    margin-top: 6px;
    max-width: 420px;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg, 10px);
    background: var(--bg-surface);
    font-size: 12.5px;
    overflow: hidden;
  }

  .turn-files-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 6px 6px 10px;
    color: var(--text-secondary);
  }

  .turn-files-title {
    color: var(--text-primary);
    font-weight: 500;
  }

  .turn-files-totals,
  .turn-file-stats {
    display: inline-flex;
    gap: 6px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  .stat-add {
    color: var(--success);
  }

  .stat-del {
    color: var(--danger);
  }

  .turn-files-actions {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .turn-files-review {
    min-height: 24px;
    padding: 2px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    color: var(--text-primary);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .turn-files-review:hover {
    background: var(--bg-surface-hover);
  }

  .turn-files-review:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .turn-files-list {
    margin: 0;
    padding: 2px 0 4px;
    list-style: none;
    border-top: 1px solid var(--border-subtle);
  }

  .turn-file {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 10px;
    min-width: 0;
  }

  .turn-file-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 11.5px;
  }

  .turn-file.more {
    color: var(--text-muted);
    font-size: 11.5px;
  }

  .act-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .act-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .act-btn:hover,
  .act-btn:focus-visible {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .act-btn.danger:hover,
  .act-btn.danger:focus-visible {
    color: var(--danger);
  }

  .msg-confirm {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
  }

  .msg-confirm-btn {
    padding: 4px 10px;
    line-height: 16px;
  }

  .edit-box {
    width: 100%;
    max-width: 620px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .edit-textarea {
    width: 100%;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-family: inherit;
    font-size: 14px;
    resize: vertical;
  }

  .edit-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .edit-hint {
    font-size: 11px;
    color: var(--text-muted);
  }

  .edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-left: auto;
  }
</style>
