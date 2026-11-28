<script lang="ts">
  import { Lock, ArrowUp, X } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import MessageBubble from './MessageBubble.svelte';
  import Composer from './Composer.svelte';
  import SharePopover from './SharePopover.svelte';
  import { store } from '../stores/app.svelte';
  import { getSwatch } from '../colors';
  import { formatMessageTimestamp, renderMarkdown } from '../markdown';

  let scrollEl: HTMLDivElement | undefined = $state();
  let shareOpen = $state(false);

  const bot = $derived(store.activeBot);
  const swatch = $derived(getSwatch(bot?.color || '#fc2c3e'));
  const isThinking = $derived(bot !== null && store.thinkingBotId === bot.id);
  const isOnboarding = $derived(bot !== null && store.onboardingBotId === bot.id);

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
</script>

<svelte:window onclick={() => (shareOpen = false)} />

<section class="chat-pane">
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
    justify-content: flex-end;
    pointer-events: auto;
    -webkit-app-region: no-drag;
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
</style>
