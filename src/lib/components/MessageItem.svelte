<script lang="ts">
  import { onDestroy, tick } from 'svelte';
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
    Wrench,
    MessageSquareText
  } from 'lucide-svelte';
  import GitDiffView from './GitDiffView.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { formatElapsedDuration } from '../chatStreams';
  import { extractMessageMarkdownPaths } from '../docComments';
  import { isUnifiedDiff } from '../diff';
  import {
    formatClockTime,
    handleMarkdownClickEvent,
    renderMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
  import { parseFormattedQuestionAnswers } from '../questionOptions';
  import { tokenizeSlashSkills } from '../slashSkills';
  import { store } from '../stores/app.svelte';
  import type { ChatMarkdownFile, ChatMessage, ToolCallRecord } from '../types';

  interface Props {
    message: ChatMessage;
    isLastAssistant?: boolean;
    contentOverride?: string | null;
  }

  let { message, isLastAssistant = false, contentOverride = null }: Props = $props();

  const DELETE_UNDO_MS = 5000;
  const EDIT_TOOL_KINDS = new Set(['edit', 'write', 'create', 'delete', 'move']);
  const FAILED_STATUSES = new Set(['failed', 'error']);

  const uid = Math.random().toString(36).slice(2, 9);
  const activityId = `msg-activity-${uid}`;
  const editHintId = `msg-edit-hint-${uid}`;

  let rowEl = $state<HTMLElement | null>(null);
  let editTextareaEl = $state<HTMLTextAreaElement | null>(null);
  let editBtnEl = $state<HTMLButtonElement | null>(null);
  let regenBtnEl = $state<HTMLButtonElement | null>(null);
  let regenConfirmBtnEl = $state<HTMLButtonElement | null>(null);

  let copied = $state(false);
  let editing = $state(false);
  let editDraft = $state('');
  let activityOpen = $state(false);
  let confirmingRegenerate = $state(false);
  let pendingDelete = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | null = null;
  let deleteToastId: string | null = null;

  const isUser = $derived(message.role === 'user');
  const displayContent = $derived(
    isUser
      ? message.content
      : contentOverride !== null
        ? contentOverride
        : stripAcpActivityMarkers(message.content)
  );
  const renderedHtml = $derived(isUser ? '' : renderMarkdown(displayContent));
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

  function docBasename(path: string): string {
    const segments = path.split(/[\\/]/).filter(Boolean);
    return segments[segments.length - 1] || path;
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
        name: docBasename(path),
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
  const failedCount = $derived(
    toolCalls.filter((tc) => FAILED_STATUSES.has(tc.status?.toLowerCase() ?? '')).length
  );
  const filesEdited = $derived.by(() => {
    const keys = new Set<string>();
    for (const tc of toolCalls) {
      if (!tc.diff && !EDIT_TOOL_KINDS.has(tc.kind?.toLowerCase() ?? '')) continue;
      keys.add(toolFilePath(tc) ?? tc.id);
    }
    return keys.size;
  });
  // The turn starts at the preceding user message; assistant created_at is when it was saved.
  const workedDuration = $derived.by(() => {
    if (!hasActivity) return null;
    const idx = store.messages.findIndex((m) => m.id === message.id);
    for (let i = idx - 1; i >= 0; i--) {
      const prev = store.messages[i];
      if (prev.role !== 'user') continue;
      const ms = Date.parse(message.created_at) - Date.parse(prev.created_at);
      if (!Number.isFinite(ms) || ms <= 0 || ms > 24 * 60 * 60 * 1000) return null;
      return formatElapsedDuration(ms);
    }
    return null;
  });
  const activitySummary = $derived.by(() => {
    const parts: string[] = [workedDuration ? `Worked ${workedDuration}` : 'Worked'];
    if (toolCalls.length > 0) {
      parts.push(`${toolCalls.length} ${toolCalls.length === 1 ? 'tool' : 'tools'}`);
    }
    if (filesEdited > 0) {
      parts.push(`${filesEdited} ${filesEdited === 1 ? 'file' : 'files'} edited`);
    }
    if (toolCalls.length === 0 && thoughts.length > 0) parts.push('thoughts');
    if (planEntries.length > 0) {
      parts.push(`${planEntries.length}-step plan`);
    }
    return parts.join(' · ');
  });

  const metaTime = $derived(formatClockTime(message.created_at));
  const metaText = $derived([message.model, metaTime].filter(Boolean).join(' · '));

  const hasVisibleBody = $derived(
    editing ||
      displayContent.trim().length > 0 ||
      message.attachments.length > 0 ||
      contextItems.length > 0 ||
      hasActivity
  );

  function toolFilePath(tc: ToolCallRecord): string | null {
    const input = tc.input;
    if (!input || typeof input !== 'object') return null;
    const rec = input as Record<string, unknown>;
    for (const key of ['file_path', 'path', 'filePath', 'abs_path', 'target_file']) {
      const val = rec[key];
      if (typeof val === 'string' && val.trim()) return val;
    }
    return null;
  }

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

  function formatJson(val: unknown): string {
    if (typeof val === 'string') return val;
    try {
      return JSON.stringify(val, null, 2);
    } catch {
      return String(val);
    }
  }

  function statusClass(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done' || s === 'ok') return 'ok';
    if (FAILED_STATUSES.has(s) || s === 'cancelled') return 'err';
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
    editBtnEl?.focus();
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
    void store.regenerateLastMessage();
  }

  function findFocusTargetAfterRemoval(): HTMLElement | null {
    if (!rowEl) return null;
    const isRow = (el: Element | null): el is HTMLElement =>
      el instanceof HTMLElement && el.classList.contains('msg-row');
    let next = rowEl.nextElementSibling;
    while (next && !isRow(next)) next = next.nextElementSibling;
    let prev = rowEl.previousElementSibling;
    while (prev && !isRow(prev)) prev = prev.previousElementSibling;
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
    rowEl?.querySelector<HTMLElement>('.act-btn.danger')?.focus();
  }

  onDestroy(() => {
    if (!deleteTimer) return;
    clearTimeout(deleteTimer);
    deleteTimer = null;
    if (deleteToastId) store.dismissToast(deleteToastId);
    void store.deleteMessage(message.id);
  });

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onOpenFile: (filePath, lineStart, lineEnd) =>
        void store.openDocFile(filePath, lineStart, lineEnd),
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
  class:last-assistant={isLastAssistant}
  data-message-id={message.id}
  aria-label={isUser ? 'Your message' : 'Assistant message'}
>
  <div class="msg-body">
    <div class="msg-content-col">
      {#if hasActivity}
        <div class="msg-activity">
          <button
            type="button"
            class="msg-activity-trigger"
            class:expanded={activityOpen}
            aria-expanded={activityOpen}
            aria-controls={activityId}
            onclick={() => (activityOpen = !activityOpen)}
          >
            <ChevronRight size={12} class="activity-chevron" aria-hidden="true" />
            <span class="msg-activity-summary">{activitySummary}</span>
            {#if failedCount > 0}
              <span class="msg-activity-failed">{failedCount} failed</span>
            {/if}
          </button>
          {#if activityOpen}
            <div id={activityId} class="msg-activity-panel" role="region" aria-label="Turn activity">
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
                <div class="activity-tools">
                  {#each toolCalls as tc (tc.id)}
                    <details class="activity-tool">
                      <summary>
                        <Wrench size={11} aria-hidden="true" />
                        <span class="activity-tool-title">{tc.title || tc.id}</span>
                        {#if tc.kind}
                          <span class="activity-tool-kind">{tc.kind}</span>
                        {/if}
                        {#if tc.status}
                          <span class={`activity-tool-status ${statusClass(tc.status)}`}>
                            {tc.status}
                          </span>
                        {/if}
                      </summary>
                      {#if tc.input != null || tc.output != null || tc.diff}
                        <div class="activity-tool-body selectable">
                          {#if tc.input != null}
                            <pre>{formatJson(tc.input)}</pre>
                          {/if}
                          {#if tc.output != null}
                            <pre>{formatJson(tc.output)}</pre>
                          {/if}
                          {#if tc.diff}
                            {#if isUnifiedDiff(tc.diff)}
                              <GitDiffView rawDiff={tc.diff} compact maxHeight="260px" />
                            {:else}
                              <pre>{tc.diff}</pre>
                            {/if}
                          {/if}
                        </div>
                      {/if}
                    </details>
                  {/each}
                </div>
              {/if}

              {#if thoughts.length > 0}
                <div class="activity-thoughts selectable">
                  {#each thoughts as thought, i (i)}
                    <p class="activity-thought">{thought}</p>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}
        </div>
      {/if}

      {#if contextItems.length > 0}
        <div class="msg-ctx-pills" aria-label="Attached context">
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
            {:else}
              <a
                class="att-file-pill"
                href={resolveAttachmentUrl(att.url)}
                download={att.original_name}
                target="_blank"
                rel="noopener noreferrer"
              >
                <Paperclip size={13} />
                <span class="att-file-name">{att.original_name}</span>
                <span class="att-file-size">{formatBytes(att.size)}</span>
                <Download size={12} />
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
      {:else if displayContent.trim()}
        {#if isUser}
          {#if parsedQaAnswers}
            <div class="user-bubble qa-bubble selectable" role="list" aria-label="Submitted answers">
              {#each parsedQaAnswers as item (item.index)}
                <div class="qa-item" role="listitem">
                  <div class="qa-question">
                    <span class="qa-num" aria-hidden="true">{item.index}</span>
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
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="md-content assistant-content selectable" onclick={handleMarkdownClick}>
            {@html renderedHtml}
          </div>
        {/if}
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
    </div>

    {#if !editing}
      <div class="msg-footer">
        {#if !isUser && metaText}
          <span class="msg-meta" title={new Date(message.created_at).toLocaleString()}>
            {metaText}
          </span>
        {/if}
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
          <div class="msg-actions" role="toolbar" aria-label="Message actions">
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
            {/if}

            {#if !isUser && isLastAssistant && !store.isActiveChatStreaming}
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
              class="act-btn danger"
              onclick={() => void requestDelete()}
              title="Delete (undo for 5s)"
              aria-label="Delete message"
            >
              <Trash2 size={13} aria-hidden="true" />
            </button>
          </div>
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

  /* 20px between turns, ~8px between rows within a turn. */
  .msg-row.user:not(:first-child) {
    padding-top: 20px;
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

  .msg-row.user .msg-body {
    align-items: flex-end;
  }

  .msg-row.user .msg-content-col {
    width: auto;
    max-width: min(620px, 90%);
    align-items: flex-end;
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
    color: var(--accent-color);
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
    transition: background-color 110ms ease, filter 110ms ease;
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
    outline: 2px solid var(--accent-color);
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

  .qa-answer :global(.qa-check) {
    color: var(--accent-color);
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
    gap: 6px;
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

  .msg-activity-trigger:hover {
    color: var(--text-primary);
    background: var(--bg-surface-hover);
  }

  .msg-activity-trigger :global(.activity-chevron) {
    flex-shrink: 0;
    transition: transform 0.16s ease;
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

  .msg-activity-panel {
    align-self: stretch;
    min-width: 0;
    max-width: 100%;
    margin-left: 7px;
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

  .activity-tools {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    max-width: 100%;
  }

  .activity-tool {
    min-width: 0;
    max-width: 100%;
    border: 1px solid var(--border-subtle);
    border-radius: 8px;
    background: var(--bg-surface);
    padding: 6px 9px;
    font-size: 12px;
  }

  .activity-tool summary {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    color: var(--text-secondary);
    font-weight: 500;
    list-style: none;
  }

  .activity-tool summary::-webkit-details-marker {
    display: none;
  }

  .activity-tool-title {
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .activity-tool-kind,
  .activity-tool-status {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .activity-tool-kind {
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .activity-tool-status {
    margin-left: auto;
  }

  .activity-tool-status.ok {
    background: color-mix(in srgb, var(--success) 14%, transparent);
    color: var(--success);
  }

  .activity-tool-status.err {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
    color: var(--danger);
  }

  .activity-tool-status.pending {
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .activity-tool-body {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
  }

  .activity-tool-body pre {
    margin: 0;
    padding: 7px 8px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    max-width: 100%;
    overflow-x: auto;
    max-height: 180px;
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
    transition: opacity 0.12s ease;
  }

  .msg-row.last-assistant .msg-actions {
    opacity: 0.6;
  }

  .msg-row:hover .msg-actions,
  .msg-row:focus-within .msg-actions {
    opacity: 1;
  }

  @media (hover: none) {
    .msg-actions {
      opacity: 1;
    }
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
    transition: background-color 0.12s ease, color 0.12s ease;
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
