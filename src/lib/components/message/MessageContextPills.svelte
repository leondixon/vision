<script lang="ts">
  import { FileText, GitBranch, Hash, MessageSquareText, MessagesSquare, Quote, Ticket } from 'lucide-svelte';
  import LinearIssueHoverPreview from '../LinearIssueHoverPreview.svelte';
  import { extractLinearPreviewFromContextItem } from '../../linearMentions';
  import { store } from '../../stores/app.svelte';
  import type { AttachedContextItem } from '../../types';

  interface Props {
    items: AttachedContextItem[];
  }

  let { items }: Props = $props();

  function getSideChatId(metadata: unknown): string | null {
    if (!metadata || typeof metadata !== 'object') return null;
    const id = (metadata as Record<string, unknown>).side_chat_id;
    return typeof id === 'string' && id.trim().length > 0 ? id : null;
  }
</script>

<div class="msg-ctx-pills" role="group" aria-label="Attached context">
  {#each items as ctx (ctx.id)}
    {@const linkedSideChatId = ctx.kind === 'side_chat' ? getSideChatId(ctx.metadata) : null}
    {#if ctx.kind === 'linear'}
      <LinearIssueHoverPreview preview={extractLinearPreviewFromContextItem(ctx)}>
        {#snippet trigger(props)}
          <button
            type="button"
            class="msg-ctx-pill clickable linear-pill"
            aria-label={`Preview Linear issue ${ctx.title}`}
            aria-expanded={props.open}
            onmouseenter={props.onmouseenter}
            onmouseleave={props.onmouseleave}
            onfocus={props.onfocus}
            onblur={props.onblur}
            onclick={props.onclick}
          >
            <Ticket size={11} aria-hidden="true" />
            <span>{ctx.title}</span>
          </button>
        {/snippet}
      </LinearIssueHoverPreview>
    {:else if ctx.kind === 'doc_comments' && ctx.ref_id}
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
        {#if ctx.kind === 'slack'}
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

<style>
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

  .msg-ctx-pill.clickable:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }
</style>
