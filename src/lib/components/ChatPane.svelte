<script lang="ts">
  import { Lock, ArrowUp, X, Hash, Plus, Upload } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import MessageBubble from './MessageBubble.svelte';
  import Composer from './Composer.svelte';
  import SharePopover from './SharePopover.svelte';
  import { store } from '../stores/app.svelte';
  import { getEffectiveSwatch } from '../colors';
  import { formatMessageTimestamp, renderMarkdown } from '../markdown';

  let scrollEl: HTMLDivElement | undefined = $state();
  let shareOpen = $state(false);
  let dragOver = $state(false);

  const bot = $derived(store.activeBot);
  const isChief = $derived(bot?.role === 'chief_of_staff');
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#fc2c3e', store.settings.accent));
  const isThinking = $derived(bot !== null && store.thinkingBotId === bot.id);
  const isOnboarding = $derived(bot !== null && store.onboardingBotId === bot.id);

  const engineLabel = $derived.by(() => {
    if (!bot?.provider) return null;
    if (bot.provider === 'claude_code') return 'Claude Code';
    if (bot.provider === 'antigravity') return 'Antigravity';
    if (bot.provider === 'anthropic') return 'Anthropic';
    return null;
  });

  // Auto-scroll to bottom when messages or streaming text change
  $effect(() => {
    void store.messages.length;
    void store.streamingText;
    void isThinking;
    if (scrollEl) {
      requestAnimationFrame(() => {
        if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
      });
    }
  });

  function shouldShowTimestamp(idx: number): boolean {
    if (idx === 0) return true;
    const prev = store.messages[idx - 1];
    const curr = store.messages[idx];
    const diff = new Date(curr.created_at).getTime() - new Date(prev.created_at).getTime();
    return diff > 1000 * 60 * 30; // 30 minutes
  }

  function findReplySource(replyId: string | null) {
    if (!replyId) return null;
    return store.messages.find((m) => m.id === replyId) ?? null;
  }

  function handleDragOver(e: DragEvent) {
    if (!e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault();
    dragOver = true;
  }

  function handleDragLeave(e: DragEvent) {
    const current = e.currentTarget as HTMLElement | null;
    if (current && e.relatedTarget && current.contains(e.relatedTarget as Node)) return;
    dragOver = false;
  }

  async function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    if (e.dataTransfer?.files && e.dataTransfer.files.length > 0) {
      await store.uploadDroppedFiles(e.dataTransfer.files, 'bot');
    }
  }
</script>

<svelte:window onclick={() => (shareOpen = false)} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section
  class="chat-pane"
  aria-label="Chat"
  ondragover={handleDragOver}
  ondragleave={handleDragLeave}
  ondrop={handleDrop}
>
  {#if dragOver}
    <div class="drop-overlay">
      <div class="drop-box">
        <Upload size={22} />
        <span>Drop files to attach</span>
      </div>
    </div>
  {/if}
  {#if bot}
    <!-- Floating top overlay bar -->
    <header class="floating-header">
      <div class="header-spacer"></div>

      <div class="header-center">
        <button
          class="bot-header-pill"
          onclick={() => (store.inspectorOpen = !store.inspectorOpen)}
          title="Inspect Bot activity & library"
        >
          <BotAvatar shape={bot.shape} color={bot.color} size={22} />
          <span class="pill-title">{bot.name}</span>
          {#if engineLabel}
            <span
              class="engine-pill"
              class:claude={bot.provider === 'claude_code'}
              class:agy={bot.provider === 'antigravity'}
            >
              {engineLabel}
            </span>
          {/if}
        </button>

        {#if store.unreadBannerCount > 0}
          <div
            class="unread-pill"
            style:background={swatch.pillBg}
            style:color={swatch.pillText}
          >
            <button
              class="unread-jump"
              onclick={() => {
                store.unreadBannerCount = 0;
                scrollEl?.scrollTo({ top: 0, behavior: 'smooth' });
              }}
            >
              <ArrowUp size={13} />
              <span>{store.unreadBannerCount} new {store.unreadBannerCount === 1 ? 'message' : 'messages'}</span>
            </button>
            <button
              class="unread-close"
              onclick={() => (store.unreadBannerCount = 0)}
              aria-label="Dismiss"
            >
              <X size={13} />
            </button>
          </div>
        {/if}
      </div>

      <div class="header-right">
        {#if isChief}
          <button
            class="new-thread-pill"
            onclick={() => (store.createThreadOpen = true)}
            title="Start a new multi-bot thread"
          >
            <Hash size={13} strokeWidth={2.2} />
            <span>New Thread</span>
            <Plus size={13} />
          </button>
        {/if}
        <div class="private-anchor">
          <button
            class="private-pill"
            class:compact={store.inspectorOpen}
            onclick={(e) => {
              e.stopPropagation();
              shareOpen = !shareOpen;
            }}
          >
            <Lock size={14} strokeWidth={1.9} />
            {#if !store.inspectorOpen}
              <span>{bot.is_private ? 'Private' : 'Shared'}</span>
            {/if}
          </button>

          {#if shareOpen}
            <SharePopover {bot} onclose={() => (shareOpen = false)} />
          {/if}
        </div>
      </div>
    </header>

    <!-- Scrollable messages -->
    <div class="messages-scroll" bind:this={scrollEl}>
      <div class="messages-inner">
        {#if store.messages.length === 0 && isOnboarding}
          <div class="time-sep">{formatMessageTimestamp(new Date().toISOString())}</div>
        {/if}

        {#each store.messages as msg, idx (msg.id)}
          {#if shouldShowTimestamp(idx)}
            <div class="time-sep">{formatMessageTimestamp(msg.created_at)}</div>
          {/if}
          <MessageBubble
            message={msg}
            botColor={bot.color}
            replySource={findReplySource(msg.reply_to_id)}
            isChiefOfStaff={isChief}
          />
        {/each}

        {#if isThinking}
          <div class="thinking-row">
            {#if store.streamingText}
              <div class="bubble bot-bubble streaming selectable">
                <div class="md-content">{@html renderMarkdown(store.streamingText)}</div>
              </div>
            {:else if isOnboarding}
              <div class="onboard-pulse">
                <BotAvatar shape={bot.shape} color={bot.color} size={28} pulsing={true} />
              </div>
            {:else}
              <div class="mascot-thinking">
                <BotAvatar shape={bot.shape} color={bot.color} size={28} animate="think" />
              </div>
            {/if}
          </div>
        {/if}
      </div>
    </div>

    <!-- Bottom composer -->
    <Composer />
  {:else}
    <div class="empty-workspace">
      <p>No Bots yet. Click <strong>+</strong> in the sidebar to create your first Bot.</p>
    </div>
  {/if}
</section>

<style>
  .chat-pane {
    flex: 1;
    min-width: 0;
    height: 100%;
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    position: relative;
  }

  .floating-header {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    padding: 11px 14px 20px;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: start;
    background: linear-gradient(to bottom, rgba(18, 18, 18, 0.94) 35%, rgba(18, 18, 18, 0) 100%);
    pointer-events: none;
    z-index: 15;
    -webkit-app-region: drag;
  }

  .header-center {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    pointer-events: auto;
    -webkit-app-region: no-drag;
  }

  .header-right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    pointer-events: auto;
    -webkit-app-region: no-drag;
  }

  .engine-pill {
    font-size: 11px;
    font-weight: 500;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: #c4c4cc;
  }

  .engine-pill.claude {
    background: rgba(249, 103, 14, 0.16);
    color: #ff9c5b;
  }

  .engine-pill.agy {
    background: rgba(24, 132, 252, 0.16);
    color: #7cc0ff;
  }

  .new-thread-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 36px;
    padding: 0 12px;
    border-radius: 999px;
    background: rgba(246, 148, 18, 0.14);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(246, 148, 18, 0.28);
    color: #ffbd59;
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    transition: background 0.14s ease;
  }

  .new-thread-pill:hover {
    background: rgba(246, 148, 18, 0.22);
    color: #ffd188;
  }

  .bot-header-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 14px 0 10px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 500;
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .bot-header-pill:hover {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.14);
  }

  .pill-title {
    white-space: nowrap;
  }

  .unread-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 8px 0 10px;
    border-radius: 999px;
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.35);
  }

  .unread-jump,
  .unread-close {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: inherit;
  }

  .private-anchor {
    position: relative;
  }

  .private-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    height: 36px;
    padding: 0 14px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #d4d4d8;
    font-size: 13.5px;
    font-weight: 500;
    transition: background 0.14s ease;
  }

  .private-pill.compact {
    width: 36px;
    padding: 0;
  }

  .private-pill:hover {
    background: rgba(42, 42, 45, 0.94);
    color: #ffffff;
  }

  .messages-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 66px 20px 14px;
  }

  .messages-inner {
    max-width: 780px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }

  .time-sep {
    text-align: center;
    font-size: 11.5px;
    color: var(--text-secondary);
    margin: 14px 0 14px;
    font-weight: 400;
  }

  .thinking-row {
    display: flex;
    justify-content: flex-start;
    margin: 6px 0 12px;
  }

  .mascot-thinking,
  .onboard-pulse {
    padding: 6px 4px;
  }

  .bubble.bot-bubble.streaming {
    background: var(--bg-surface);
    border: 1px solid rgba(255, 255, 255, 0.05);
    border-radius: 18px;
    padding: 11px 16px;
    max-width: 78%;
    font-size: 14.5px;
    line-height: 1.48;
  }

  .empty-workspace {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .drop-overlay {
    position: absolute;
    inset: 12px;
    border-radius: 18px;
    background: rgba(18, 18, 22, 0.78);
    backdrop-filter: blur(6px);
    border: 2px dashed rgba(77, 155, 255, 0.7);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 60;
    pointer-events: none;
  }

  .drop-box {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    color: #ffffff;
    font-size: 15px;
    font-weight: 600;
  }
</style>
