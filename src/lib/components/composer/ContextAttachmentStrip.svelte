<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    AlertCircle,
    FileText,
    GitBranch,
    Hash,
    MessageSquareText,
    MessagesSquare,
    Paperclip,
    Quote,
    RotateCcw,
    Ticket,
    X
  } from 'lucide-svelte';
  import LinearIssueHoverPreview from '../LinearIssueHoverPreview.svelte';
  import { Spinner } from '../ui';
  import { resolveAttachmentUrl } from '../../api';
  import { extractLinearPreviewFromContextItem } from '../../linearMentions';
  import { store } from '../../stores/app.svelte';
  import type { AttachedContextItem } from '../../types';
  import type { ComposerAttachment } from './types';

  interface Props {
    chatId?: string | null;
    contextItems: AttachedContextItem[];
    attachments: ComposerAttachment[];
    onRemoveContextItem?: (id: string) => void;
    onRetryAttachment: (key: string) => void;
    onRemoveAttachment: (key: string) => void;
  }

  let {
    chatId = null,
    contextItems,
    attachments,
    onRemoveContextItem,
    onRetryAttachment,
    onRemoveAttachment
  }: Props = $props();

  function handleRemoveContextItem(id: string) {
    if (onRemoveContextItem) onRemoveContextItem(id);
    else store.removeContextItem(id);
  }

  function handleLinearPillClick(
    e: MouseEvent,
    url: string | null | undefined,
    fallback: (e: MouseEvent) => void
  ) {
    if ((e.metaKey || e.ctrlKey) && url) {
      e.preventDefault();
      e.stopPropagation();
      store.openExternalUrl(url);
      return;
    }
    fallback(e);
  }

  let flashIds = $state<Record<string, boolean>>({});
  let knownIds: Set<string> | null = null;
  let lastChatKey: string | null | undefined = undefined;
  const flashTimers = new Set<ReturnType<typeof setTimeout>>();

  // Flash context pills added from elsewhere (e.g. side chat "Quote as outcome") so the user sees where it went.
  // Reset tracking when switching chats so returning to a chat does not flash its existing pills.
  $effect(() => {
    const currentChatKey = chatId ?? '__new__';
    const ids = contextItems.map((item) => item.id);
    if (lastChatKey !== currentChatKey) {
      lastChatKey = currentChatKey;
      knownIds = new Set(ids);
      flashIds = {};
      return;
    }
    if (knownIds) {
      const added = ids.filter((id) => !knownIds!.has(id));
      if (added.length > 0) {
        flashIds = { ...flashIds, ...Object.fromEntries(added.map((id) => [id, true])) };
        const timer = setTimeout(() => {
          flashTimers.delete(timer);
          const next = { ...flashIds };
          for (const id of added) delete next[id];
          flashIds = next;
        }, 1000);
        flashTimers.add(timer);
      }
    }
    knownIds = new Set(ids);
  });

  onDestroy(() => {
    for (const timer of flashTimers) clearTimeout(timer);
    flashTimers.clear();
  });
</script>

{#if contextItems.length > 0}
  <div class="ctx-strip" role="group" aria-label="Attached context items">
    {#each contextItems as item (item.id)}
      <div
        class="ctx-card"
        class:ctx-wide={item.kind === 'quote' || item.kind === 'side_chat' || item.kind === 'doc_comments'}
        class:ctx-flash={flashIds[item.id]}
        title={item.kind === 'linear' ? undefined : item.snippet}
      >
        <span class="ctx-icon" aria-hidden="true">
          {#if item.kind === 'linear'}
            <Ticket size={12} />
          {:else if item.kind === 'slack'}
            <Hash size={12} />
          {:else if item.kind === 'diff'}
            <GitBranch size={12} />
          {:else if item.kind === 'quote'}
            <Quote size={12} />
          {:else if item.kind === 'side_chat'}
            <MessagesSquare size={12} />
          {:else if item.kind === 'doc_comments'}
            <MessageSquareText size={12} />
          {:else}
            <FileText size={12} />
          {/if}
        </span>
        {#if item.kind === 'linear'}
          <LinearIssueHoverPreview preview={extractLinearPreviewFromContextItem(item)}>
            {#snippet trigger(props)}
              <button
                type="button"
                class="ctx-info ctx-open"
                aria-label={`Preview Linear issue ${item.title}`}
                aria-expanded={props.open}
                onmouseenter={props.onmouseenter}
                onmouseleave={props.onmouseleave}
                onfocus={props.onfocus}
                onblur={props.onblur}
                onclick={(e) => handleLinearPillClick(e, item.url, props.onclick)}
              >
                <span class="ctx-title">{item.title}</span>
                {#if item.subtitle}
                  <span class="ctx-sub">{item.subtitle}</span>
                {/if}
              </button>
            {/snippet}
          </LinearIssueHoverPreview>
        {:else if item.kind === 'doc_comments' && item.ref_id}
          <button
            type="button"
            class="ctx-info ctx-open"
            aria-label={`Open ${item.title} in document viewer`}
            title={item.snippet}
            onclick={() => void store.openDocFile(item.ref_id)}
          >
            <span class="ctx-title">{item.title}</span>
            {#if item.subtitle}
              <span class="ctx-sub">{item.subtitle}</span>
            {/if}
          </button>
        {:else}
          <span class="ctx-info">
            <span class="ctx-title">{item.title}</span>
            {#if item.subtitle}
              <span class="ctx-sub">{item.subtitle}</span>
            {/if}
          </span>
        {/if}
        <button
          type="button"
          class="chip-remove"
          onclick={() => handleRemoveContextItem(item.id)}
          aria-label={`Remove context ${item.title}`}
        >
          <X size={12} />
        </button>
      </div>
    {/each}
  </div>
{/if}

{#if attachments.length > 0}
  <div class="att-strip" role="group" aria-label="Pending attachments">
    {#each attachments as item (item.key)}
      {@const thumbSrc =
        item.previewUrl ?? (item.attachment ? resolveAttachmentUrl(item.attachment.url) : null)}
      <div
        class="att-chip"
        class:uploading={item.uploading}
        class:failed={Boolean(item.error)}
        aria-busy={item.uploading ? 'true' : undefined}
        title={item.error ? `Upload failed: ${item.error}` : undefined}
      >
        {#if item.error}
          <AlertCircle size={12} class="att-fail-ico" aria-hidden="true" />
        {:else if item.isImage && thumbSrc}
          <img src={thumbSrc} alt={item.name} class="att-thumb" />
        {:else if item.uploading}
          <Spinner size={12} />
        {:else}
          <Paperclip size={12} />
        {/if}
        <span class="att-name">{item.name}</span>
        {#if item.error}
          <span class="sr-only">upload failed</span>
          {#if item.upload}
            <button
              type="button"
              class="att-retry"
              onclick={() => onRetryAttachment(item.key)}
              aria-label={`Retry uploading ${item.name}`}
              title="Retry upload"
            >
              <RotateCcw size={11} aria-hidden="true" />
              <span>Retry</span>
            </button>
          {/if}
        {/if}
        <button
          type="button"
          class="chip-remove"
          onclick={() => onRemoveAttachment(item.key)}
          aria-label={`Remove ${item.name}`}
        >
          <X size={12} />
        </button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .ctx-strip,
  .att-strip {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .ctx-card {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 9px;
    background: var(--accent-soft);
    font-size: 12px;
    color: var(--text-primary);
    max-width: 260px;
  }

  .ctx-card.ctx-wide {
    max-width: 340px;
  }

  .ctx-open {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    border-radius: 4px;
  }

  .ctx-open:hover .ctx-title {
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  .ctx-open:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .ctx-icon {
    color: var(--accent-text);
    display: inline-flex;
    flex-shrink: 0;
  }

  .ctx-info {
    display: inline-flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
  }

  .ctx-title {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-sub {
    font-size: 11px;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .ctx-card.ctx-flash {
    animation: ctx-flash 1s ease-out;
  }

  @keyframes ctx-flash {
    0%,
    40% {
      box-shadow: 0 0 0 2px var(--accent-color);
    }
    100% {
      box-shadow: 0 0 0 0 transparent;
    }
  }

  .att-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 8px;
    background: var(--bg-surface-hover);
    font-size: 12px;
    color: var(--text-primary);
    transition: opacity var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .att-chip.uploading {
    opacity: 0.72;
  }

  .att-chip.failed {
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: var(--danger);
  }

  .att-chip :global(.att-fail-ico) {
    color: var(--danger);
    flex-shrink: 0;
  }

  .att-thumb {
    width: 22px;
    height: 22px;
    border-radius: 4px;
    object-fit: cover;
  }

  .att-name {
    max-width: 140px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .att-retry {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 6px;
    border-radius: 6px;
    border: none;
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .att-retry:hover {
    background: color-mix(in srgb, var(--danger) 16%, transparent);
  }

  .chip-remove {
    border: none;
    background: transparent;
    color: var(--text-muted);
    cursor: pointer;
    padding: 0;
    display: inline-flex;
  }

  .chip-remove:hover {
    color: var(--text-primary);
  }

  @media (prefers-reduced-motion: reduce) {
    .ctx-card.ctx-flash {
      animation: none;
      outline: 2px solid var(--focus-ring);
    }
  }
</style>
