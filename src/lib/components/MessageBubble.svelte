<script lang="ts">
  import {
    Smile,
    Reply,
    MoreHorizontal,
    Copy,
    FileText,
    Hash,
    ArrowRight,
    RefreshCw,
    Pencil,
    Trash2,
    ThumbsUp,
    ThumbsDown
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import ArtifactCard from './ArtifactCard.svelte';
  import { renderMarkdown, handleMarkdownClickEvent } from '../markdown';
  import { resolveAttachmentUrl } from '../api';
  import { store } from '../stores/app.svelte';
  import type { Message } from '../types';

  interface Props {
    message: Message;
    botColor: string;
    replySource?: Message | null;
    isChiefOfStaff?: boolean;
    isThread?: boolean;
  }

  let {
    message,
    botColor,
    replySource = null,
    isChiefOfStaff = false,
    isThread = false
  }: Props = $props();

  let menuPos = $state<{ x: number; y: number } | null>(null);
  let editing = $state(false);
  let editDraft = $state('');
  let feedbackOpen = $state<'positive' | 'negative' | null>(null);
  let feedbackText = $state('');
  let feedbackScope = $state<'bot' | 'project' | 'all'>('bot');
  let savingFeedback = $state(false);
  const quickEmojis = ['👍', '👎', '❤️', '😂', '🎉'];

  const matchedBotProject = $derived.by(() => {
    if (!feedbackOpen) return null;
    const bot = store.bots.find((b) => b.id === message.bot_id);
    const wd = bot?.working_dir?.trim().replace(/\/+$/, '');
    if (!wd) return null;
    return store.projects.find((p) => p.path.trim().replace(/\/+$/, '') === wd) ?? null;
  });

  const isUser = $derived(message.role === 'user');
  const html = $derived(message.content ? renderMarkdown(message.content) : '');

  $effect(() => {
    if (!menuPos) return;
    const onWinClick = () => {
      menuPos = null;
    };
    window.addEventListener('click', onWinClick);
    return () => window.removeEventListener('click', onWinClick);
  });

  const threadRefParticipants = $derived.by(() => {
    const ref = message.thread_ref;
    if (!ref) return [];
    const liveThread = store.threads.find((t) => t.id === ref.thread_id);
    if (liveThread && liveThread.participants.length > 0) {
      return liveThread.participants.map((p) => ({
        id: p.bot_id,
        name: p.name,
        shape: p.shape,
        color: p.color
      }));
    }
    return ref.participant_ids
      .map((id) => store.bots.find((b) => b.id === id))
      .filter((b): b is NonNullable<typeof b> => Boolean(b))
      .map((b) => ({ id: b.id, name: b.name, shape: b.shape, color: b.color }));
  });

  function openMenuAt(x: number, y: number) {
    menuPos = {
      x: Math.max(8, Math.min(x, window.innerWidth - 230)),
      y: Math.max(8, Math.min(y, window.innerHeight - 280))
    };
  }

  function handleContextMenu(e: MouseEvent) {
    e.preventDefault();
    openMenuAt(e.clientX, e.clientY);
  }

  function startEdit() {
    menuPos = null;
    editDraft = message.content;
    editing = true;
  }

  function cancelEdit() {
    editing = false;
    editDraft = '';
  }

  function openFeedback(polarity: 'positive' | 'negative') {
    if (feedbackOpen === polarity) {
      feedbackOpen = null;
      return;
    }
    feedbackOpen = polarity;
    feedbackScope = 'bot';
    feedbackText = '';
  }

  function cancelFeedback() {
    feedbackOpen = null;
    feedbackText = '';
  }

  async function submitFeedback() {
    if (!feedbackOpen || savingFeedback) return;
    const trimmed = feedbackText.trim();
    if (!trimmed) return;
    savingFeedback = true;
    try {
      await store.createLesson({
        bot_id: feedbackScope === 'bot' ? message.bot_id : null,
        project_id: feedbackScope === 'project' ? (matchedBotProject?.id ?? null) : null,
        polarity: feedbackOpen,
        lesson: trimmed,
        category: 'general',
        source_message_id: message.id,
        source_excerpt: message.content.slice(0, 280),
        enabled: true
      });
      feedbackOpen = null;
      feedbackText = '';
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to save lesson');
    } finally {
      savingFeedback = false;
    }
  }

  async function saveEdit() {
    const trimmed = editDraft.trim();
    editing = false;
    if (!trimmed || trimmed === message.content) return;
    if (isThread) {
      await store.editThreadMessage(message.id, trimmed);
    } else {
      await store.editMessage(message.id, trimmed);
    }
  }

  async function handleDelete() {
    menuPos = null;
    if (isThread) {
      await store.deleteThreadMessage(message.id);
    } else {
      await store.deleteMessage(message.id);
    }
  }

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenFile: (path, lineStart, lineEnd) => {
        store.openFileInViewer(path, { lineStart, lineEnd });
      },
      onOpenUrl: (href, openExternal) => {
        if (openExternal) {
          void store.openExternalUrl(href);
        } else {
          store.openUrlInViewer(href);
        }
      }
    });
  }
</script>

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
          {#each card.options as opt, idx (`${opt.letter}-${idx}`)}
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
        {#if editing}
          <div class="edit-box">
            <!-- svelte-ignore a11y_autofocus -->
            <textarea
              class="edit-textarea selectable"
              rows="3"
              autofocus
              bind:value={editDraft}
              onkeydown={(e) => {
                if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                  e.preventDefault();
                  saveEdit();
                }
                if (e.key === 'Escape') cancelEdit();
              }}
            ></textarea>
            <div class="edit-actions">
              <button class="edit-btn ghost" onclick={cancelEdit}>Cancel</button>
              <button class="edit-btn primary" onclick={saveEdit}>Save</button>
            </div>
          </div>
        {:else if message.content}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="bubble selectable"
            class:user-bubble={isUser}
            class:bot-bubble={!isUser}
            oncontextmenu={handleContextMenu}
            onclick={handleMarkdownClick}
          >
            {#if isUser}
              {message.content}
            {:else}
              <div class="md-content">{@html html}</div>
            {/if}
          </div>
        {/if}

        {#if !editing}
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
              title="Edit"
              onclick={startEdit}
            >
              <Pencil size={14} />
            </button>
            {#if !isUser && !message.card}
              <button
                type="button"
                class="h-btn"
                class:fb-active-pos={feedbackOpen === 'positive'}
                title="Good response — reinforce a lesson"
                aria-label="Thumbs up — reinforce a lesson from this response"
                aria-pressed={feedbackOpen === 'positive'}
                onclick={() => openFeedback('positive')}
              >
                <ThumbsUp size={13} />
              </button>
              <button
                type="button"
                class="h-btn"
                class:fb-active-neg={feedbackOpen === 'negative'}
                title="Needs improvement — teach a correction"
                aria-label="Thumbs down — teach a correction from this response"
                aria-pressed={feedbackOpen === 'negative'}
                onclick={() => openFeedback('negative')}
              >
                <ThumbsDown size={13} />
              </button>
              <button
                class="h-btn"
                title="Regenerate"
                onclick={() => store.regenerateMessage(message.id)}
              >
                <RefreshCw size={14} />
              </button>
            {/if}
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
        {/if}
      </div>

      {#if feedbackOpen && !isUser}
        <div
          class="feedback-bar"
          role="region"
          aria-label={feedbackOpen === 'positive'
            ? 'Save positive feedback lesson'
            : 'Save correction lesson'}
        >
          <div class="fb-header">
            <label class="fb-label" for={`fb-input-${message.id}`}>
              {feedbackOpen === 'positive'
                ? 'What should this bot keep doing?'
                : 'What should this bot do differently next time?'}
            </label>
            <div class="fb-scope" role="group" aria-label="Lesson scope">
              <button
                type="button"
                class="fb-scope-btn"
                class:active={feedbackScope === 'bot'}
                aria-pressed={feedbackScope === 'bot'}
                onclick={() => (feedbackScope = 'bot')}
              >
                This bot
              </button>
              {#if matchedBotProject}
                <button
                  type="button"
                  class="fb-scope-btn"
                  class:active={feedbackScope === 'project'}
                  aria-pressed={feedbackScope === 'project'}
                  title={`Scope to project: ${matchedBotProject.name}`}
                  onclick={() => (feedbackScope = 'project')}
                >
                  This project
                </button>
              {/if}
              <button
                type="button"
                class="fb-scope-btn"
                class:active={feedbackScope === 'all'}
                aria-pressed={feedbackScope === 'all'}
                onclick={() => (feedbackScope = 'all')}
              >
                All bots
              </button>
            </div>
          </div>
          <div class="fb-row">
            <input
              id={`fb-input-${message.id}`}
              type="text"
              class="fb-input selectable"
              placeholder={feedbackOpen === 'positive'
                ? 'e.g., Keep summaries concise with exact file paths'
                : 'e.g., Avoid dumping raw JSON without explaining it'}
              bind:value={feedbackText}
              onkeydown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  void submitFeedback();
                } else if (e.key === 'Escape') {
                  e.preventDefault();
                  cancelFeedback();
                }
              }}
            />
            <button
              type="button"
              class="edit-btn ghost"
              disabled={savingFeedback}
              onclick={cancelFeedback}
            >
              Cancel
            </button>
            <button
              type="button"
              class="edit-btn primary"
              disabled={!feedbackText.trim() || savingFeedback}
              onclick={() => void submitFeedback()}
            >
              {savingFeedback ? 'Saving…' : 'Save'}
            </button>
          </div>
        </div>
      {/if}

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
              <button
                type="button"
                class="file-card"
                onclick={() => store.openAttachmentInViewer(att)}
              >
                <FileText size={16} />
                <span>{att.original_name}</span>
              </button>
            {/if}
          {/each}
        </div>
      {/if}

      {#if (message.artifacts?.length ?? 0) > 0}
        <div class="artifacts-wrap" class:is-user={isUser}>
          {#each message.artifacts ?? [] as art (art.id)}
            <ArtifactCard artifact={art} />
          {/each}
        </div>
      {/if}

      {#if message.thread_ref}
        {@const tref = message.thread_ref}
        <div class="thread-ref-card">
          <div class="tr-top">
            <span class="tr-hash"><Hash size={13} strokeWidth={2.3} /></span>
            <span class="tr-slug">#{tref.slug}</span>
            <span class="tr-badge">Thread created</span>
          </div>
          {#if tref.title}
            <div class="tr-title">{tref.title}</div>
          {/if}
          {#if tref.topic}
            <div class="tr-topic">{tref.topic}</div>
          {/if}
          <div class="tr-foot">
            <div class="tr-avatars">
              {#each threadRefParticipants.slice(0, 5) as p (p.id)}
                <span class="tr-av" title={p.name}>
                  <BotAvatar shape={p.shape} color={p.color} size={22} outlined={true} />
                </span>
              {/each}
            </div>
            <button
              class="tr-open-btn"
              onclick={() => store.selectThread(tref.thread_id)}
            >
              <span>Open #{tref.slug}</span>
              <ArrowRight size={13} />
            </button>
          </div>
        </div>
      {/if}

      {#if message.reactions.length > 0}
        <div class="reactions-bar" class:is-user={isUser}>
          {#each message.reactions as r (r.emoji)}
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
      {#each quickEmojis as em (em)}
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
    {#if !message.card}
      <button class="ctx-item" onclick={startEdit}>
        <Pencil size={14} />
        <span>Edit</span>
      </button>
    {/if}
    {#if !isUser && !message.card}
      <button
        class="ctx-item"
        onclick={() => {
          menuPos = null;
          store.regenerateMessage(message.id);
        }}
      >
        <RefreshCw size={14} />
        <span>Regenerate</span>
      </button>
    {/if}
    {#if isChiefOfStaff}
      <button
        class="ctx-item"
        onclick={() => {
          menuPos = null;
          store.spinUpThreadFromMessage(message);
        }}
      >
        <Hash size={14} />
        <span>Spin up thread</span>
      </button>
    {/if}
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
    <div class="ctx-div"></div>
    <button class="ctx-item danger" onclick={handleDelete}>
      <Trash2 size={14} />
      <span>Delete</span>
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
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    border-radius: 20px;
    padding: 9px 15px;
    white-space: pre-wrap;
  }

  .edit-box {
    width: min(460px, 70vw);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .edit-textarea {
    width: 100%;
    background: var(--bg-surface);
    border: 1px solid rgba(255, 255, 255, 0.2);
    border-radius: 12px;
    padding: 9px 12px;
    font-size: 14px;
    line-height: 1.45;
    color: var(--text-strong);
    resize: vertical;
    outline: none;
  }

  .edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .edit-btn {
    padding: 5px 11px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
  }

  .edit-btn.ghost {
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .edit-btn.ghost:hover {
    background: rgba(255, 255, 255, 0.12);
    color: var(--text-strong);
  }

  .edit-btn.primary {
    background: #1884fc;
    color: #ffffff;
  }

  .edit-btn.primary:hover {
    background: #146ed4;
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

  .ctx-item.danger {
    color: #f04d58;
  }

  .ctx-item.danger:hover {
    background: rgba(240, 77, 88, 0.12);
  }

  .thread-ref-card {
    margin-top: 8px;
    width: 390px;
    max-width: 100%;
    background: linear-gradient(145deg, rgba(31, 31, 36, 0.96), rgba(24, 24, 28, 0.96));
    border: 1px solid rgba(246, 148, 18, 0.25);
    border-radius: 15px;
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
  }

  .tr-top {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .tr-hash {
    width: 20px;
    height: 20px;
    border-radius: 6px;
    background: rgba(246, 148, 18, 0.16);
    color: #ffbd59;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tr-slug {
    font-size: 13px;
    font-weight: 600;
    color: #ffbd59;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tr-badge {
    margin-left: auto;
    font-size: 10.5px;
    font-weight: 500;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.06);
    padding: 2px 7px;
    border-radius: 999px;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .tr-title {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .tr-topic {
    font-size: 12.5px;
    color: var(--text-secondary);
    line-height: 1.4;
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .tr-foot {
    margin-top: 4px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }

  .tr-avatars {
    display: flex;
    align-items: center;
    flex-shrink: 0;
  }

  .tr-av {
    display: inline-flex;
    margin-left: -6px;
  }

  .tr-av:first-child {
    margin-left: 0;
  }

  .tr-open-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 11px;
    border-radius: 999px;
    background: rgba(246, 148, 18, 0.18);
    border: 1px solid rgba(246, 148, 18, 0.32);
    color: #ffbd59;
    font-size: 12.5px;
    font-weight: 500;
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: background 0.12s ease;
  }

  .tr-open-btn span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tr-open-btn :global(svg) {
    flex-shrink: 0;
  }

  .tr-open-btn:hover {
    background: rgba(246, 148, 18, 0.28);
    color: #ffd591;
  }

  .artifacts-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 6px;
    align-items: flex-start;
  }

  .artifacts-wrap.is-user {
    align-items: flex-end;
  }

  .h-btn:focus-visible,
  .fb-scope-btn:focus-visible,
  .fb-input:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .h-btn.fb-active-pos {
    color: #34d399;
    background: rgba(52, 211, 153, 0.14);
  }

  .h-btn.fb-active-neg {
    color: #f87171;
    background: rgba(248, 113, 113, 0.14);
  }

  .feedback-bar {
    margin-top: 8px;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 560px;
  }

  .fb-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .fb-label {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .fb-scope {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid var(--border-subtle);
  }

  .fb-scope-btn {
    padding: 3px 9px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-secondary);
    background: transparent;
    border: none;
    cursor: pointer;
    transition: background 0.12s ease, color 0.12s ease;
  }

  .fb-scope-btn.active {
    background: var(--bg-surface-active);
    color: var(--text-strong);
  }

  .fb-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .fb-input {
    flex: 1;
    min-width: 0;
    height: 32px;
    padding: 0 10px;
    border-radius: 9px;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 12.5px;
  }
</style>
