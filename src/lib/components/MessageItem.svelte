<script lang="ts">
  import { Copy, Check, Pencil, Trash2, RefreshCw, Paperclip, Download } from 'lucide-svelte';
  import { resolveAttachmentUrl } from '../api';
  import { formatModelLabel } from '../models';
  import {
    formatMessageTimestamp,
    handleMarkdownClickEvent,
    renderMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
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
  const modelLabel = $derived(
    message.model ? formatModelLabel(message.model, store.providerModels) : ''
  );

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

<article class="msg-row" class:user={isUser} aria-label={isUser ? 'Your message' : 'Assistant message'}>
  <div class="msg-body">
    <div class="msg-meta">
      <span class="msg-author">{isUser ? 'You' : modelLabel || 'Assistant'}</span>
      <span class="msg-time">{formatMessageTimestamp(message.created_at)}</span>
    </div>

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
        <div class="user-bubble">{displayContent}</div>
      {:else}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="md-content assistant-content" onclick={handleMarkdownClick}>
          {@html renderedHtml}
        </div>
      {/if}
    {/if}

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
            <Check size={13} />
          {:else}
            <Copy size={13} />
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
            <Pencil size={13} />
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
            <RefreshCw size={13} />
          </button>
        {/if}

        <button
          type="button"
          class="act-btn danger"
          onclick={() => void store.deleteMessage(message.id)}
          title="Delete"
          aria-label="Delete message"
        >
          <Trash2 size={13} />
        </button>
      </div>
    {/if}
  </div>
</article>

<style>
  .msg-row {
    display: flex;
    flex-direction: column;
    padding: 12px 0;
  }

  .msg-row.user {
    align-items: flex-end;
  }

  .msg-body {
    max-width: min(760px, 100%);
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .msg-row.user .msg-body {
    align-items: flex-end;
  }

  .msg-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .msg-author {
    font-weight: 600;
    color: var(--text-secondary);
  }

  .user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    padding: 10px 14px;
    border-radius: 14px;
    font-size: 14px;
    line-height: 1.55;
    white-space: pre-wrap;
    word-break: break-word;
    max-width: min(620px, 90%);
  }

  .assistant-content {
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-primary);
  }

  .msg-attachments {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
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
    display: flex;
    align-items: center;
    gap: 4px;
    opacity: 0;
    transition: opacity 0.12s ease;
  }

  .msg-row:hover .msg-actions,
  .msg-row:focus-within .msg-actions {
    opacity: 1;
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
