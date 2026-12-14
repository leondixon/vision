<script lang="ts">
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
    MessagesSquare
  } from 'lucide-svelte';
  import { resolveAttachmentUrl } from '../api';
  import {
    handleMarkdownClickEvent,
    renderMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
  import { tokenizeSlashSkills } from '../slashSkills';
  import { store } from '../stores/app.svelte';
  import type { ChatMessage } from '../types';

  interface Props {
    message: ChatMessage;
    isLastAssistant?: boolean;
  }

  let { message, isLastAssistant = false }: Props = $props();

  let copied = $state(false);
  let editing = $state(false);
  let editDraft = $state('');

  const isUser = $derived(message.role === 'user');
  const displayContent = $derived(
    isUser ? message.content : stripAcpActivityMarkers(message.content)
  );
  const renderedHtml = $derived(isUser ? '' : renderMarkdown(displayContent));
  const userSegments = $derived(
    isUser ? tokenizeSlashSkills(displayContent, store.skills) : []
  );
  const contextItems = $derived(message.context_items ?? []);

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

  async function copyContent() {
    try {
      if (window.clankers?.copyText) {
        await window.clankers.copyText(displayContent);
      } else {
        await navigator.clipboard.writeText(displayContent);
      }
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      store.showToast('Failed to copy');
    }
  }

  function startEdit() {
    editDraft = message.content;
    editing = true;
  }

  async function saveEdit() {
    const trimmed = editDraft.trim();
    if (!trimmed) return;
    await store.editMessage(message.id, trimmed);
    editing = false;
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: async (code) => {
        try {
          if (window.clankers?.copyText) {
            await window.clankers.copyText(code);
          } else {
            await navigator.clipboard.writeText(code);
          }
          store.showToast('Code copied');
        } catch {
          // ignore
        }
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

<article
  class="msg-row"
  class:user={isUser}
  data-message-id={message.id}
  aria-label={isUser ? 'Your message' : 'Assistant message'}
>
  <div class="msg-body">
    <div class="msg-content-col">
      {#if contextItems.length > 0}
        <div class="msg-ctx-pills" aria-label="Attached context">
          {#each contextItems as ctx (ctx.id)}
            {@const linkedSideChatId = ctx.kind === 'side_chat' ? getSideChatId(ctx.metadata) : null}
            {#if linkedSideChatId}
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
            class="edit-textarea"
            bind:value={editDraft}
            rows={3}
            aria-label="Edit message"
            onkeydown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                e.preventDefault();
                void saveEdit();
              } else if (e.key === 'Escape') {
                e.preventDefault();
                editing = false;
              }
            }}
          ></textarea>
          <div class="edit-actions">
            <button type="button" class="btn-secondary" onclick={() => (editing = false)}>
              Cancel
            </button>
            <button type="button" class="btn-primary" onclick={() => void saveEdit()}>
              Save
            </button>
          </div>
        </div>
      {:else if displayContent.trim()}
        {#if isUser}
          <div class="user-bubble selectable">{#each userSegments as seg}{#if seg.skill}<span
                class="skill-token"
                title={seg.skill.description || `Skill: /${seg.skill.name}`}
              >{seg.text}</span>{:else}{seg.text}{/if}{/each}</div>
        {:else}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="md-content assistant-content selectable" onclick={handleMarkdownClick}>
            {@html renderedHtml}
          </div>
        {/if}
      {/if}
    </div>

    {#if !editing}
      <div class="msg-actions" role="toolbar" aria-label="Message actions">
        <button
          type="button"
          class="act-btn"
          onclick={() => void copyContent()}
          title="Copy"
          aria-label="Copy message"
        >
          {#if copied}
            <Check size={12} />
          {:else}
            <Copy size={12} />
          {/if}
        </button>

        {#if isUser}
          <button
            type="button"
            class="act-btn"
            onclick={startEdit}
            title="Edit"
            aria-label="Edit message"
          >
            <Pencil size={12} />
          </button>
        {/if}

        {#if !isUser && isLastAssistant && !store.isActiveChatStreaming}
          <button
            type="button"
            class="act-btn"
            onclick={() => void store.regenerateLastMessage()}
            title="Regenerate"
            aria-label="Regenerate response"
          >
            <RefreshCw size={12} />
          </button>
        {/if}

        <button
          type="button"
          class="act-btn danger"
          onclick={() => void store.deleteMessage(message.id)}
          title="Delete"
          aria-label="Delete message"
        >
          <Trash2 size={12} />
        </button>
      </div>
    {/if}
  </div>
</article>

<style>
  .msg-row {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    max-width: 100%;
    padding: 5px 0;
  }

  .msg-row:hover,
  .msg-row:focus-within {
    z-index: 10;
  }

  .msg-row.user {
    align-items: flex-end;
  }

  .msg-row.user:not(:first-child) {
    padding-top: 9px;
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
    flex-direction: row;
    align-items: flex-end;
    justify-content: flex-end;
    gap: 6px;
  }

  .msg-row.user .msg-content-col {
    width: auto;
    max-width: min(620px, calc(100% - 84px));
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
    font-size: 13.5px;
    line-height: 1.48;
    white-space: pre-wrap;
    word-break: break-word;
    overflow-wrap: anywhere;
    max-width: 100%;
  }

  .skill-token {
    color: var(--skill-blue);
    font-weight: 500;
  }

  .assistant-content {
    min-width: 0;
    max-width: 100%;
    overflow-wrap: anywhere;
    font-size: 13.5px;
    line-height: 1.52;
    color: var(--text-primary);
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

  .msg-actions {
    position: absolute;
    top: calc(100% + 2px);
    left: 0;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 7px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-subtle);
    box-shadow: 0 2px 8px rgba(0, 0, 0, 0.18);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.12s ease;
    z-index: 10;
  }

  .msg-actions::before {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    top: -6px;
    height: 6px;
  }

  .msg-row.user .msg-actions {
    position: static;
    order: -1;
    flex-shrink: 0;
    padding: 0;
    margin-bottom: 4px;
    border: none;
    background: transparent;
    box-shadow: none;
  }

  .msg-row.user .msg-actions::before {
    display: none;
  }

  .msg-row:hover .msg-actions,
  .msg-row:focus-within .msg-actions {
    opacity: 1;
    pointer-events: auto;
  }

  .act-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .act-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .act-btn.danger:hover {
    color: var(--danger);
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

  .edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .btn-primary,
  .btn-secondary {
    padding: 5px 12px;
    border-radius: 7px;
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .btn-primary {
    background: var(--accent-color);
    color: #fff;
    border: none;
  }

  .btn-secondary {
    background: var(--bg-surface);
    color: var(--text-primary);
    border: 1px solid var(--border-subtle);
  }
</style>
