<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import {
    Lock,
    ArrowUp,
    ArrowDown,
    X,
    Hash,
    Plus,
    Upload,
    Square,
    MoreHorizontal,
    Settings,
    Trash2,
    Eraser,
    Users,
    Sparkles,
    Globe,
    RotateCcw,
    Check
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import MessageBubble from './MessageBubble.svelte';
  import Composer from './Composer.svelte';
  import SharePopover from './SharePopover.svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
  import { store } from '../stores/app.svelte';
  import { api, type ContextUsageResponse } from '../api';
  import {
    estimateActiveContextTokens,
    formatCompactTokens,
    getContextHealth,
    CONTEXT_BUDGET_TOOLTIP
  } from '../contextBudget';
  import { getEffectiveSwatch } from '../colors';
  import {
    formatMessageTimestamp,
    renderMarkdown,
    handleMarkdownClickEvent,
    stripAcpActivityMarkers
  } from '../markdown';

  let scrollEl: HTMLDivElement | undefined = $state();
  let messagesInnerEl: HTMLDivElement | undefined = $state();
  let shareOpen = $state(false);
  let headerMenuOpen = $state(false);
  let confirmClear = $state(false);
  let dragOver = $state(false);
  let isNearBottom = $state(true);
  let lastBotId: string | null = null;
  let resettingContext = $state(false);
  let contextResetDone = $state(false);
  let contextResetTimer: ReturnType<typeof setTimeout> | null = null;
  let liveContextUsage = $state<ContextUsageResponse | null>(null);
  let contextLoadSeq = 0;
  let lastContextBotId: string | null = null;
  let wasThinkingForContext = false;

  function handleSelectionQuote(selectedText: string, anchorEl: HTMLElement | null) {
    const msgId = anchorEl?.closest<HTMLElement>('[data-msg-id]')?.dataset.msgId;
    const replyMessage = msgId ? (store.messages.find((m) => m.id === msgId) ?? null) : null;
    store.quoteIntoChat('bot', selectedText, { replyMessage });
  }

  const bot = $derived(store.activeBot);
  const isChief = $derived(bot?.role === 'chief_of_staff');
  const swatch = $derived(getEffectiveSwatch(bot?.color || '#fc2c3e', store.settings.accent));
  const isThinking = $derived(bot !== null && store.thinkingBotId === bot.id);
  const isOnboarding = $derived(bot !== null && store.onboardingBotId === bot.id);
  const messageById = $derived(new Map(store.messages.map((m) => [m.id, m])));
  const estimatedContextTokens = $derived(
    estimateActiveContextTokens(store.messages, { maxTurns: 24 })
  );
  const hasLiveContextTokens = $derived(
    liveContextUsage !== null && liveContextUsage.active_tokens > 0
  );
  const activeContextTokens = $derived(
    hasLiveContextTokens ? liveContextUsage!.active_tokens : estimatedContextTokens
  );
  const contextHealth = $derived(getContextHealth(activeContextTokens));
  const contextLabel = $derived(formatCompactTokens(activeContextTokens));
  const contextSourceLabel = $derived.by(() => {
    if (hasLiveContextTokens && liveContextUsage?.source === 'claude_live') {
      return 'Measured';
    }
    if (hasLiveContextTokens && liveContextUsage?.source === 'acp_estimated') {
      return 'Session est.';
    }
    return 'Est.';
  });
  const contextTooltip = $derived(`${contextSourceLabel} · ${CONTEXT_BUDGET_TOOLTIP}`);
  const contextAriaLabel = $derived(
    `${contextSourceLabel} active context: ${contextLabel} tokens`
  );

  async function loadBotContext(botId: string) {
    const seq = ++contextLoadSeq;
    try {
      const usage = await api.getBotContext(botId);
      if (seq !== contextLoadSeq || store.activeBot?.id !== botId) return;
      liveContextUsage = usage;
    } catch {
      if (seq !== contextLoadSeq || store.activeBot?.id !== botId) return;
      liveContextUsage = null;
    }
  }

  $effect(() => {
    const id = bot?.id ?? null;
    const thinking = isThinking;
    untrack(() => {
      if (!id) {
        lastContextBotId = null;
        wasThinkingForContext = false;
        contextLoadSeq++;
        liveContextUsage = null;
        return;
      }
      const botChanged = id !== lastContextBotId;
      const streamFinished = !botChanged && wasThinkingForContext && !thinking;
      if (botChanged) {
        lastContextBotId = id;
        liveContextUsage = null;
      }
      wasThinkingForContext = thinking;
      if (botChanged || streamFinished) {
        void loadBotContext(id);
      }
    });
  });

  async function handleResetBotContext() {
    if (!bot || resettingContext) return;
    const targetBotId = bot.id;
    resettingContext = true;
    contextLoadSeq++;
    liveContextUsage = null;
    try {
      await api.resetBotContext(targetBotId);
      if (store.activeBot?.id === targetBotId) {
        contextResetDone = true;
        if (contextResetTimer) clearTimeout(contextResetTimer);
        contextResetTimer = setTimeout(() => {
          contextResetDone = false;
          contextResetTimer = null;
        }, 2500);
      }
      store.showToast('Context reset');
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to reset context');
    } finally {
      resettingContext = false;
    }
  }

  let scrollRaf: number | null = null;
  function scheduleScrollToBottom() {
    if (scrollRaf !== null) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = null;
      if (scrollEl && isNearBottom) {
        scrollEl.scrollTop = scrollEl.scrollHeight;
      }
    });
  }

  onDestroy(() => {
    if (scrollRaf !== null) cancelAnimationFrame(scrollRaf);
    if (contextResetTimer) clearTimeout(contextResetTimer);
  });

  function handleScroll() {
    if (!scrollEl) return;
    const distance = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
    isNearBottom = distance < 80;
  }

  function scrollToBottom(smooth = true) {
    if (!scrollEl) return;
    isNearBottom = true;
    scrollEl.scrollTo({
      top: scrollEl.scrollHeight,
      behavior: smooth ? 'smooth' : 'auto'
    });
  }

  // Reset scroll position when switching bots
  $effect(() => {
    const id = bot?.id ?? null;
    if (id !== lastBotId) {
      lastBotId = id;
      isNearBottom = true;
      headerMenuOpen = false;
      confirmClear = false;
      contextResetDone = false;
      if (contextResetTimer) {
        clearTimeout(contextResetTimer);
        contextResetTimer = null;
      }
      if (scrollEl && !store.highlightMessageId) {
        requestAnimationFrame(() => {
          if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
        });
      }
    }
  });

  // Auto-scroll to bottom only when user is near bottom
  $effect(() => {
    void store.messages.length;
    void store.streamingText;
    void isThinking;
    if (scrollEl && isNearBottom && !store.highlightMessageId) {
      scheduleScrollToBottom();
    }
  });

  // Scroll to highlighted message when jumped from SearchModal
  $effect(() => {
    const targetId = store.highlightMessageId;
    void store.messages.length;
    if (!targetId || !scrollEl) return;
    requestAnimationFrame(() => {
      const el = scrollEl?.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(targetId)}"]`);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
    });
  });

  function jumpToFirstUnread() {
    const count = store.unreadBannerCount;
    store.unreadBannerCount = 0;
    if (!scrollEl || store.messages.length === 0) return;
    const idx = Math.max(0, store.messages.length - count);
    const firstUnread = store.messages[idx];
    if (firstUnread) {
      const el = scrollEl.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(firstUnread.id)}"]`);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
        return;
      }
    }
    scrollEl.scrollTo({ top: 0, behavior: 'smooth' });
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

  function shouldShowTimestamp(idx: number): boolean {
    if (idx === 0) return true;
    const prev = store.messages[idx - 1];
    const curr = store.messages[idx];
    const diff = new Date(curr.created_at).getTime() - new Date(prev.created_at).getTime();
    return diff > 1000 * 60 * 30; // 30 minutes
  }

  function findReplySource(replyId: string | null) {
    if (!replyId) return null;
    return messageById.get(replyId) ?? null;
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

<svelte:window
  onclick={() => {
    shareOpen = false;
    headerMenuOpen = false;
    confirmClear = false;
  }}
/>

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
        <div class="bot-header-group">
          <button
            class="bot-header-pill"
            onclick={() => (store.inspectorOpen = !store.inspectorOpen)}
            title="Inspect Bot activity & library"
          >
            <BotAvatar shape={bot.shape} color={bot.color} size={22} />
            <span class="pill-title">{bot.name}</span>
          </button>
        </div>

        {#if store.unreadBannerCount > 0}
          <div
            class="unread-pill"
            style:background={swatch.pillBg}
            style:color={swatch.pillText}
          >
            <button
              class="unread-jump"
              onclick={jumpToFirstUnread}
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
        <div class="context-budget-group" role="group" aria-label="AI context budget">
          <span
            class="context-pill health-{contextHealth}"
            role="status"
            aria-label={contextAriaLabel}
            title={contextTooltip}
          >
            <span class="context-dot" aria-hidden="true"></span>
            <span class="context-value">{contextLabel}</span>
          </span>
          <button
            type="button"
            class="context-reset-btn"
            class:is-reset={contextResetDone}
            disabled={resettingContext}
            aria-label="Start fresh AI context"
            title={contextResetDone
              ? 'Context reset — next reply starts fresh'
              : 'Start fresh AI context (clears active AI session, keeps chat history)'}
            onclick={handleResetBotContext}
          >
            {#if contextResetDone}
              <Check size={12} strokeWidth={2.4} aria-hidden="true" />
              <span aria-live="polite">Context reset</span>
            {:else}
              <RotateCcw
                size={12}
                strokeWidth={2}
                aria-hidden="true"
                class={resettingContext ? 'ctx-spin' : ''}
              />
              {#if !store.inspectorOpen}
                <span>Fresh Context</span>
              {/if}
            {/if}
          </button>
        </div>
        <button
          type="button"
          class="viewer-hdr-pill"
          class:active={store.viewerOpen}
          onclick={() => store.toggleViewer()}
          title="Toggle Browser & Files Viewer (⌘E)"
          aria-label="Toggle Browser and Files Viewer"
          aria-pressed={store.viewerOpen}
        >
          <Globe size={13} strokeWidth={2} aria-hidden="true" />
          {#if !store.inspectorOpen}
            <span>Viewer</span>
          {/if}
          {#if store.viewerTabs.length > 0 || store.artifacts.length > 0}
            <span class="viewer-hdr-count">{store.viewerTabs.length || store.artifacts.length}</span>
          {/if}
        </button>
        {#if isChief}
          <button
            class="new-thread-pill"
            onclick={() => store.openCreateThread()}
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
            title={bot.is_private ? 'Private — click to manage sharing' : 'Shared — click to manage sharing'}
            aria-label={bot.is_private ? 'Private bot sharing settings' : 'Shared bot sharing settings'}
            onclick={(e) => {
              e.stopPropagation();
              headerMenuOpen = false;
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

        <div class="header-menu-anchor">
          <button
            class="header-more-btn"
            title="Chat & bot options"
            aria-label="Chat and bot options"
            onclick={(e) => {
              e.stopPropagation();
              shareOpen = false;
              confirmClear = false;
              headerMenuOpen = !headerMenuOpen;
            }}
          >
            <MoreHorizontal size={16} />
          </button>

          {#if headerMenuOpen}
            <div
              class="header-dropdown"
              role="menu"
              tabindex="-1"
              onclick={(e) => e.stopPropagation()}
              onkeydown={(e) => {
                if (e.key === 'Escape') {
                  e.preventDefault();
                  e.stopPropagation();
                  headerMenuOpen = false;
                }
              }}
            >
              <button
                class="hmenu-item"
                onclick={() => {
                  headerMenuOpen = false;
                  store.botSettingsTab = 'general';
                  store.botSettingsOpen = true;
                }}
              >
                <Settings size={14} />
                <span>Bot Settings</span>
              </button>
              <button
                class="hmenu-item"
                disabled={store.messages.length === 0}
                onclick={async () => {
                  if (!confirmClear) {
                    confirmClear = true;
                    return;
                  }
                  headerMenuOpen = false;
                  confirmClear = false;
                  await store.clearMessages(bot.id);
                }}
              >
                <Eraser size={14} />
                <span>{confirmClear ? 'Click again to clear' : 'Clear chat history'}</span>
              </button>
              <div class="hmenu-divider"></div>
              <button
                class="hmenu-item danger"
                onclick={() => {
                  headerMenuOpen = false;
                  store.deleteTarget = bot;
                }}
              >
                <Trash2 size={14} />
                <span>Delete Bot</span>
              </button>
            </div>
          {/if}
        </div>
      </div>
    </header>

    <!-- Scrollable messages -->
    <div
      class="messages-scroll"
      class:has-unread={store.unreadBannerCount > 0}
      bind:this={scrollEl}
      onscroll={handleScroll}
    >
      <div class="messages-inner" bind:this={messagesInnerEl}>
        <SelectionCommentBar
          container={messagesInnerEl}
          label="Quote in chat"
          icon="quote"
          onCommentSelection={handleSelectionQuote}
        />
        {#if store.messages.length === 0 && isOnboarding}
          <div class="time-sep">{formatMessageTimestamp(new Date().toISOString())}</div>
        {/if}

        {#each store.messages as msg, idx (msg.id)}
          {#if shouldShowTimestamp(idx)}
            <div class="time-sep">{formatMessageTimestamp(msg.created_at)}</div>
          {/if}
          <div
            class="msg-anchor"
            class:msg-highlight={store.highlightMessageId === msg.id}
            data-msg-id={msg.id}
          >
            <MessageBubble
              message={msg}
              botColor={bot.color}
              replySource={findReplySource(msg.reply_to_id)}
              isChiefOfStaff={isChief}
            />
          </div>
        {/each}

        {#if isThinking}
          <div class="thinking-row">
            {#if store.streamingText}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="bubble bot-bubble streaming selectable" onclick={handleMarkdownClick}>
                <div class="md-content">{@html renderMarkdown(stripAcpActivityMarkers(store.streamingText))}</div>
              </div>
            {:else if isOnboarding}
              <div class="onboard-pulse">
                <BotAvatar shape={bot.shape} color={bot.color} size={28} pulsing={true} />
              </div>
            {:else}
              <div class="mascot-thinking">
                <BotAvatar shape={bot.shape} color={bot.color} size={28} animate="think" />
                <span class="thinking-actor">{bot.name} is working…</span>
              </div>
            {/if}
            <button
              class="stop-stream-pill"
              onclick={() => store.stopStreaming(bot.id)}
              title="Stop generating"
            >
              <Square size={11} fill="currentColor" />
              <span>Stop</span>
            </button>
          </div>
        {/if}
      </div>
    </div>

    {#if !isNearBottom && store.messages.length > 0}
      <button
        class="scroll-bottom-btn"
        onclick={() => scrollToBottom(true)}
        title="Scroll to bottom"
        aria-label="Scroll to bottom"
      >
        <ArrowDown size={15} />
        <span>Scroll to bottom</span>
      </button>
    {/if}

    <!-- Bottom composer -->
    <Composer />
  {:else}
    <div class="empty-workspace">
      <div class="empty-card">
        <div class="empty-ico">
          <Sparkles size={24} />
        </div>
        <h3>No active Bot</h3>
        <p>Create a custom AI Bot or start from a ready-made template to begin chatting.</p>
        <div class="empty-actions">
          <button class="empty-btn primary" onclick={() => (store.createBotOpen = true)}>
            <Plus size={15} />
            <span>Create a Bot</span>
          </button>
          <button class="empty-btn" onclick={() => (store.teamBotsOpen = true)}>
            <Users size={15} />
            <span>Browse Templates</span>
          </button>
        </div>
      </div>
    </div>
  {/if}
</section>

<style>
  .chat-pane {
    flex: 1;
    min-width: 300px;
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

  .bot-header-group {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 36px;
    padding: 0 12px 0 10px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    transition: background 0.14s ease, border-color 0.14s ease;
  }

  .bot-header-group:hover {
    background: rgba(42, 42, 45, 0.94);
    border-color: rgba(255, 255, 255, 0.14);
  }

  .bot-header-pill {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 100%;
    padding: 0;
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 500;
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

  .messages-scroll.has-unread {
    padding-top: 98px;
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
    align-items: flex-end;
    gap: 10px;
    justify-content: flex-start;
    margin: 6px 0 12px;
  }

  .stop-stream-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 11px;
    border-radius: 999px;
    background: rgba(240, 77, 88, 0.16);
    border: 1px solid rgba(240, 77, 88, 0.34);
    color: #ff6b75;
    font-size: 12px;
    font-weight: 500;
    flex-shrink: 0;
    transition: background 0.12s ease;
  }

  .stop-stream-pill:hover {
    background: rgba(240, 77, 88, 0.26);
    color: #ff8a92;
  }

  .msg-anchor {
    border-radius: 14px;
    transition: background 0.3s ease, box-shadow 0.3s ease;
  }

  .msg-anchor.msg-highlight {
    background: rgba(24, 132, 252, 0.14);
    box-shadow: 0 0 0 2px rgba(24, 132, 252, 0.4);
    padding: 4px 6px;
    margin: -4px -6px 6px;
  }

  .scroll-bottom-btn {
    position: absolute;
    bottom: 84px;
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 13px;
    border-radius: 999px;
    background: rgba(31, 31, 35, 0.94);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.14);
    color: #f4f4f5;
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
    z-index: 20;
    transition: background 0.12s ease, transform 0.12s ease;
  }

  .scroll-bottom-btn:hover {
    background: rgba(45, 45, 50, 0.98);
    transform: translateX(-50%) translateY(-1px);
  }

  .header-menu-anchor {
    position: relative;
  }

  .header-more-btn {
    width: 36px;
    height: 36px;
    border-radius: 50%;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: #d4d4d8;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background 0.14s ease, color 0.14s ease;
  }

  .header-more-btn:hover {
    background: rgba(42, 42, 45, 0.94);
    color: #ffffff;
  }

  .header-dropdown {
    position: absolute;
    top: 42px;
    right: 0;
    width: 206px;
    background: #1d1d1f;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 14px;
    padding: 6px;
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.55);
    z-index: 40;
    animation: fade-in 0.12s ease-out;
  }

  .hmenu-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border-radius: 9px;
    font-size: 13px;
    color: var(--text-primary);
    text-align: left;
    transition: background 0.1s ease;
  }

  .hmenu-item:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.08);
  }

  .hmenu-item:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .hmenu-item.danger {
    color: #f04d58;
  }

  .hmenu-item.danger:hover {
    background: rgba(240, 77, 88, 0.12);
  }

  .hmenu-divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 5px 4px;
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
    padding: 24px;
    color: var(--text-secondary);
  }

  .empty-card {
    max-width: 360px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }

  .empty-ico {
    width: 48px;
    height: 48px;
    border-radius: 16px;
    background: rgba(24, 132, 252, 0.14);
    border: 1px solid rgba(24, 132, 252, 0.28);
    color: #7cc0ff;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .empty-card h3 {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .empty-card p {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .empty-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 6px;
  }

  .empty-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 36px;
    padding: 0 14px;
    border-radius: 10px;
    font-size: 13.5px;
    font-weight: 500;
    background: var(--bg-surface);
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: var(--text-primary);
    transition: background 0.12s ease;
  }

  .empty-btn:hover {
    background: rgba(255, 255, 255, 0.1);
  }

  .empty-btn.primary {
    background: #1884fc;
    border-color: transparent;
    color: #ffffff;
  }

  .empty-btn.primary:hover {
    background: #146ed4;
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

  .viewer-hdr-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    padding: 0 11px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    transition: background-color 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .viewer-hdr-pill:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .viewer-hdr-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .viewer-hdr-count {
    font-size: 11px;
    font-weight: 700;
    padding: 0 5px;
    min-width: 17px;
    height: 17px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    display: inline-flex;
    align-items: center;
    justify-content: center;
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

  .thinking-actor {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-secondary);
    margin-left: 6px;
  }

  .context-budget-group {
    display: inline-flex;
    align-items: center;
    height: 32px;
    padding: 0 3px 0 9px;
    gap: 5px;
    border-radius: 999px;
    background: rgba(31, 31, 33, 0.88);
    backdrop-filter: blur(14px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    flex-shrink: 0;
  }

  .context-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--text-secondary);
    white-space: nowrap;
    cursor: default;
  }

  .context-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .context-pill.health-ok .context-dot {
    background: #34d399;
    box-shadow: 0 0 0 2px rgba(52, 211, 153, 0.18);
  }

  .context-pill.health-warn {
    color: #fbbf24;
  }

  .context-pill.health-warn .context-dot {
    background: #f59e0b;
    box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.22);
  }

  .context-pill.health-high {
    color: #ff6b75;
  }

  .context-pill.health-high .context-dot {
    background: #f04d58;
    box-shadow: 0 0 0 2px rgba(240, 77, 88, 0.24);
  }

  .context-reset-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid rgba(255, 255, 255, 0.07);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    white-space: nowrap;
    transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
  }

  .context-reset-btn:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.12);
    border-color: rgba(255, 255, 255, 0.16);
    color: var(--text-strong);
  }

  .context-reset-btn:focus-visible {
    outline: 2px solid var(--accent-color, #1884fc);
    outline-offset: 1px;
  }

  .context-reset-btn:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .context-reset-btn.is-reset {
    background: rgba(52, 211, 153, 0.16);
    border-color: rgba(52, 211, 153, 0.35);
    color: #34d399;
  }

  :global(.ctx-spin) {
    animation: ctx-spin-anim 0.85s linear infinite;
  }

  @keyframes ctx-spin-anim {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  :global(:root[data-theme='light']) .context-budget-group {
    background: rgba(255, 255, 255, 0.88);
    border-color: rgba(15, 23, 42, 0.1);
  }

  :global(:root[data-theme='light']) .context-reset-btn {
    background: rgba(15, 23, 42, 0.05);
    border-color: rgba(15, 23, 42, 0.09);
    color: var(--text-primary);
  }

  :global(:root[data-theme='light']) .context-reset-btn:hover:not(:disabled) {
    background: rgba(15, 23, 42, 0.1);
    border-color: rgba(15, 23, 42, 0.16);
    color: var(--text-strong);
  }

  :global(:root[data-theme='light']) .context-pill.health-warn {
    color: #b45309;
  }

  :global(:root[data-theme='light']) .context-pill.health-high {
    color: #dc2626;
  }

  :global(:root[data-theme='light']) .context-reset-btn.is-reset {
    background: rgba(16, 185, 129, 0.14);
    border-color: rgba(16, 185, 129, 0.35);
    color: #047857;
  }
</style>
