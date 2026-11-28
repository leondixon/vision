<script lang="ts">
  import { Smile, Reply, MoreHorizontal, Copy, FileText } from 'lucide-svelte';
  import { renderMarkdown } from '../markdown';
  import { resolveAttachmentUrl } from '../api';
  import { getSwatch } from '../colors';
  import { store } from '../stores/app.svelte';
  import type { Message } from '../types';

  interface Props {
    message: Message;
    botColor: string;
    replySource?: Message | null;
  }

  let { message, botColor, replySource = null }: Props = $props();

  let menuPos = $state<{ x: number; y: number } | null>(null);
  const quickEmojis = ['👍', '👎', '❤️', '😂', '🎉'];

  const swatch = $derived(getSwatch(botColor));
  const isUser = $derived(message.role === 'user');
  const html = $derived(renderMarkdown(message.content));

  function openMenuAt(x: number, y: number) {
    menuPos = {
      x: Math.min(x, window.innerWidth - 230),
      y: Math.min(y, window.innerHeight - 190)
    };
  }

  function handleContextMenu(e: MouseEvent) {
    e.preventDefault();
    openMenuAt(e.clientX, e.clientY);
  }
</script>

<svelte:window onclick={() => (menuPos = null)} />

<div class="msg-row" class:is-user={isUser}>
  <div class="msg-col" class:is-user={isUser}>
    {#if replySource}
      <div class="reply-quote">
        <span class="rq-line"></span>
        <span class="rq-text">{replySource.content || 'Attachment'}</span>
      </div>
    {/if}

    {#if message.card}
      {@const card = message.card}
      <div class="interactive-card" class:dimmed={card.dismissed}>
        <div class="card-title">{card.question}</div>
        <div class="card-options">
          {#each card.options as opt, idx}
            <button
              class="card-option"
              class:selected={card.answered_index === idx}
              class:is-other={opt.is_other}
              disabled={card.dismissed}
              onclick={() => store.answerCard(message, idx)}
            >
              <span class="opt-letter">{opt.letter}</span>
              <span class="opt-label">{opt.label}</span>
            </button>
          {/each}
        </div>
      </div>
    {:else}
      <div class="bubble-line" class:is-user={isUser}>
        {#if message.content}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="bubble selectable"
            class:user-bubble={isUser}
            class:bot-bubble={!isUser}
            style:background={isUser ? swatch.bubbleBg : undefined}
            oncontextmenu={handleContextMenu}
          >
            {#if isUser}
              {message.content}
            {:else}
              <div class="md-content">{@html html}</div>
            {/if}
          </div>
        {/if}

        <!-- Inline hover actions matching 17_msg_hover.png -->
        <div class="hover-actions">
          <button
            class="h-btn"
            title="React"
            onclick={(e) => {
              e.stopPropagation();
              const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
              openMenuAt(rect.left, rect.bottom + 6);
            }}
          >
            <Smile size={14} />
          </button>
          <button
            class="h-btn"
            title="Reply"
            onclick={() => (store.replyTo = message)}
          >
            <Reply size={14} />
          </button>
          <button
            class="h-btn"
            title="More"
            onclick={(e) => {
              e.stopPropagation();
              const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
              openMenuAt(rect.left, rect.bottom + 6);
            }}
          >
            <MoreHorizontal size={14} />
          </button>
        </div>
      </div>

      {#if message.attachments.length > 0}
        <div class="attachments-wrap" class:is-user={isUser}>
          {#each message.attachments as att (att.id)}
            {#if att.is_image}
              <button
                class="img-card"
                onclick={() => (store.lightboxAttachment = att)}
                title={att.original_name}
              >
                <img src={resolveAttachmentUrl(att.url)} alt={att.original_name} />
              </button>
            {:else}
              <a
                class="file-card"
                href={resolveAttachmentUrl(att.url)}
                target="_blank"
                rel="noopener noreferrer"
              >
                <FileText size={16} />
                <span>{att.original_name}</span>
              </a>
            {/if}
          {/each}
        </div>
      {/if}

      {#if message.reactions.length > 0}
        <div class="reactions-bar" class:is-user={isUser}>
          {#each message.reactions as r}
            <button
              class="reaction-pill"
              onclick={() => store.toggleReaction(message.id, r.emoji)}
            >
              <span>{r.emoji}</span>
              {#if r.count > 1}
                <span class="r-count">{r.count}</span>
              {/if}
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</div>

{#if menuPos}
  <div
    class="msg-context"
    role="menu"
    tabindex="-1"
    style:left="{menuPos.x}px"
    style:top="{menuPos.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === 'Escape' && (menuPos = null)}
  >
    <div class="emoji-row">
      {#each quickEmojis as em}
        <button
          class="emoji-btn"
          onclick={() => {
            menuPos = null;
            store.toggleReaction(message.id, em);
          }}
        >
          {em}
        </button>
      {/each}
    </div>
    <div class="ctx-div"></div>
    <button
      class="ctx-item"
      onclick={() => {
        menuPos = null;
        store.replyTo = message;
      }}
    >
      <Reply size={14} />
      <span>Reply</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        menuPos = null;
        store.copyText(message.content, 'Message copied');
      }}
    >
      <Copy size={14} />
      <span>Copy</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        menuPos = null;
        store.copyText(message.request_id, 'Request ID copied');
      }}
    >
      <Copy size={14} />
      <span>Copy request ID</span>
    </button>
  </div>
{/if}

<style>
  .msg-row {
    display: flex;
    justify-content: flex-start;
    margin-bottom: 10px;
  }

  .msg-row.is-user {
    justify-content: flex-end;
  }

  .msg-col {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    max-width: 78%;
  }

  .msg-col.is-user {
    align-items: flex-end;
  }

  .reply-quote {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-bottom: 4px;
    padding: 3px 8px;
    font-size: 12px;
    color: var(--text-secondary);
    max-width: 320px;
  }

  .rq-line {
    width: 2px;
    height: 14px;
    background: rgba(255, 255, 255, 0.25);
    border-radius: 2px;
    flex-shrink: 0;
  }

  .rq-text {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .bubble-line {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .bubble-line.is-user {
    flex-direction: row-reverse;
  }

  .bubble {
    padding: 11px 16px;
    border-radius: 18px;
    font-size: 14.5px;
    line-height: 1.48;
    word-break: break-word;
  }

  .bot-bubble {
    background: var(--bg-surface);
    border: 1px solid rgba(255, 255, 255, 0.05);
    color: #ededed;
  }

  .user-bubble {
    color: #ffffff;
    border-radius: 20px;
    padding: 9px 15px;
  }

  .hover-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity 0.12s ease;
    flex-shrink: 0;
  }

  .bubble-line:hover .hover-actions {
    opacity: 1;
  }

  .h-btn {
    width: 26px;
    height: 26px;
    border-radius: 7px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .h-btn:hover {
    background: rgba(255, 255, 255, 0.08);
    color: #ffffff;
  }

  .interactive-card {
    background: var(--bg-surface);
    border: 1px solid rgba(255, 255, 255, 0.07);
    border-radius: 18px;
    padding: 16px 18px;
    width: 490px;
    max-width: 100%;
    transition: opacity 0.2s ease;
  }

  .interactive-card.dimmed {
    opacity: 0.56;
  }

  .card-title {
    font-size: 14.5px;
    font-weight: 600;
    color: #f3f3f3;
    margin-bottom: 12px;
  }

  .card-options {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .card-option {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 8px 8px;
    border-radius: 10px;
    text-align: left;
    font-size: 14px;
    color: #e4e4e7;
    transition: background 0.12s ease;
  }

  .card-option:not(:disabled):hover {
    background: rgba(255, 255, 255, 0.06);
  }

  .card-option.is-other .opt-label {
    color: var(--text-muted);
  }

  .card-option:disabled {
    cursor: default;
  }

  .opt-letter {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: #29292c;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #a1a1aa;
    font-size: 12px;
    font-weight: 500;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .card-option.selected .opt-letter {
    background: #ffffff;
    color: #111111;
  }

  .attachments-wrap {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .attachments-wrap.is-user {
    align-items: flex-end;
  }

  .img-card {
    border-radius: 14px;
    overflow: hidden;
    max-width: 340px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    display: block;
    transition: transform 0.15s ease;
  }

  .img-card:hover {
    transform: scale(1.01);
  }

  .img-card img {
    display: block;
    width: 100%;
    height: auto;
    max-height: 240px;
    object-fit: cover;
  }

  .file-card {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: 12px;
    background: #1f1f21;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    text-decoration: none;
    font-size: 13px;
  }

  .reactions-bar {
    display: flex;
    gap: 6px;
    margin-top: 6px;
  }

  .reactions-bar.is-user {
    justify-content: flex-end;
  }

  .reaction-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 8px;
    border-radius: 999px;
    background: #232325;
    border: 1px solid rgba(255, 255, 255, 0.09);
    font-size: 13px;
  }

  .r-count {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .msg-context {
    position: fixed;
    width: 218px;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.6);
    z-index: 250;
    animation: fade-in 0.1s ease-out;
  }

  .emoji-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 6px;
  }

  .emoji-btn {
    width: 32px;
    height: 32px;
    border-radius: 8px;
    font-size: 17px;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.1s ease, transform 0.1s ease;
  }

  .emoji-btn:hover {
    background: rgba(255, 255, 255, 0.09);
    transform: scale(1.12);
  }

  .ctx-div {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 5px 4px;
  }

  .ctx-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 8px;
    font-size: 13.5px;
    color: var(--text-primary);
    text-align: left;
  }

  .ctx-item:hover {
    background: rgba(255, 255, 255, 0.08);
  }
</style>
