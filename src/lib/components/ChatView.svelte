<script module lang="ts">
  /** Latest message id seen per chat, so returning to an unchanged idle chat can restore its scroll. */
  const lastSeenMessageIdByChat = new Map<string, string>();
</script>

<script lang="ts">
  import {
    Folder,
    Upload,
    Camera,
    ExternalLink,
    ArrowDown,
    ChevronRight,
    Loader2,
    Sparkles
  } from 'lucide-svelte';
  import { tick, untrack } from 'svelte';
  import { fade, fly, slide } from 'svelte/transition';
  import ApprovalCard from './ApprovalCard.svelte';
  import ChatComposer from './ChatComposer.svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import ClankLaunchCard from './ClankLaunchCard.svelte';
  import ContextDrawer from './ContextDrawer.svelte';
  import MessageItem from './MessageItem.svelte';
  import PermissionCard from './PermissionCard.svelte';
  import QuestionOptionsCard from './QuestionOptionsCard.svelte';
  import ResizeHandle from './ResizeHandle.svelte';
  import SelectionToolbar from './SelectionToolbar.svelte';
  import StreamingStatusRow from './StreamingStatusRow.svelte';
  import TaskPlanCard from './TaskPlanCard.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { stripAcpActivityMarkers } from '../markdown';
  import {
    DRAWER_DEFAULT_WIDTH,
    DRAWER_MAX_WIDTH,
    DRAWER_MIN_WIDTH,
    MIN_MAIN_WIDTH
  } from '../panelResize';
  import { store } from '../stores/app.svelte';
  import { swarmStore } from '../stores/swarm.svelte';
  import { sortChatClanksForFeed } from '../clankCard';
  import { deriveChatSessionStatus } from '../chatStatus';
  import { extractQuestionOptionsWithRemainder } from '../questionOptions';
  import { computeSelectionPopoverPosition } from '../sideChat';
  import {
    createStickToBottomController,
    getSavedScrollPosition,
    prefersReducedMotion,
    saveScrollPosition,
    scrollBehavior,
    type SavedScrollPosition,
    type StickToBottomController,
    type StickToBottomParams,
    type StickToBottomState
  } from '../stickToBottom';
  import type { BrowserScreenshot, ChatMessage } from '../types';

  let workspaceEl = $state<HTMLElement | null>(null);
  let emblemFailed = $state(false);
  let chatColumnEl = $state<HTMLDivElement | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let messagesInnerEl = $state<HTMLDivElement | null>(null);
  let composerDockEl = $state<HTMLDivElement | null>(null);
  let composerRef = $state<ReturnType<typeof ChatComposer> | undefined>();
  let dragOver = $state(false);
  let stick: StickToBottomController | null = null;
  let showJumpPill = $state(false);
  /** `store.messages.length` when the reader scrolled away from the bottom; drives the "↓ N new" pill. */
  let leftBottomAtCount = $state<number | null>(null);
  let flashMessageId = $state<string | null>(null);
  let completionAnnouncement = $state('');
  let showEarlierClanks = $state(false);
  let dismissedOptionMsgIds = $state<Record<string, boolean>>({});
  let pendingAnnouncement = $state('');
  const announcedPendingIds = new Set<string>();

  interface ActiveSelection {
    text: string;
    sourceMessageId: string | null;
    top: number;
    left: number;
  }
  let activeSelection = $state<ActiveSelection | null>(null);

  const chat = $derived(store.activeChat);
  const activeProject = $derived(store.activeProject);
  const isStreaming = $derived(store.isActiveChatStreaming);
  const hasPendingInput = $derived(
    store.activeChatPermissions.length > 0 || store.activeChatApprovals.length > 0
  );
  const sessionStatus = $derived(deriveChatSessionStatus({ isStreaming, hasPendingInput }));

  // Same shape as the persisted reply so MessageItem renders identical structure before and after chat:done.
  const streamingShell = $derived.by((): ChatMessage | null => {
    if (!isStreaming || !chat) return null;
    return {
      id: `streaming-${chat.id}`,
      chat_id: chat.id,
      role: 'assistant',
      content: store.streamingContent,
      model: null,
      attachments: [],
      thoughts: store.streamingThoughts,
      tool_calls: store.streamingToolCalls,
      plan: store.streamingPlan,
      context_items: [],
      created_at: ''
    };
  });

  const lastAssistantId = $derived.by(() => {
    for (let i = store.messages.length - 1; i >= 0; i--) {
      if (store.messages[i].role === 'assistant') return store.messages[i].id;
    }
    return null;
  });

  const lastUserId = $derived.by(() => {
    for (let i = store.messages.length - 1; i >= 0; i--) {
      if (store.messages[i].role === 'user') return store.messages[i].id;
    }
    return null;
  });

  /** One pass: each assistant row's turn start (preceding user message), instead of a findIndex per row. */
  const turnStartById = $derived.by(() => {
    const map = new Map<string, string>();
    let turnStart: string | null = null;
    for (const m of store.messages) {
      if (m.role === 'user') turnStart = m.created_at;
      else if (turnStart) map.set(m.id, turnStart);
    }
    return map;
  });

  // After a turn ends its plan lives in the final message's activity panel; only show the live plan here.
  const activePlan = $derived(isStreaming ? store.streamingPlan : []);

  const lastQuestionOptions = $derived.by(() => {
    if (isStreaming || hasPendingInput) return null;
    const lastMsg = store.messages[store.messages.length - 1];
    if (!lastMsg || lastMsg.role !== 'assistant' || !lastMsg.content) return null;
    const { questions, remainingMarkdown } = extractQuestionOptionsWithRemainder(
      stripAcpActivityMarkers(lastMsg.content)
    );
    if (questions.length === 0) return null;
    return { messageId: lastMsg.id, questions, remainingMarkdown };
  });

  const activeQuestionOptions = $derived(
    lastQuestionOptions && !dismissedOptionMsgIds[lastQuestionOptions.messageId]
      ? lastQuestionOptions
      : null
  );

  const dismissedSuggestionCount = $derived(
    lastQuestionOptions && dismissedOptionMsgIds[lastQuestionOptions.messageId]
      ? lastQuestionOptions.questions.reduce((n, q) => n + q.options.length, 0)
      : 0
  );

  function dismissQuestionOptions(messageId: string) {
    dismissedOptionMsgIds = { ...dismissedOptionMsgIds, [messageId]: true };
  }

  function restoreQuestionOptions(messageId: string) {
    const { [messageId]: _restored, ...rest } = dismissedOptionMsgIds;
    dismissedOptionMsgIds = rest;
  }

  async function submitQuestionOptions(messageId: string, replyText: string) {
    dismissQuestionOptions(messageId);
    const sent = store.sendMessage(replyText);
    followOwnSend();
    await sent;
  }

  const trayApprovals = $derived(
    chat ? store.otherPendingApprovals : store.pendingApprovals.filter((a) => a.status === 'pending')
  );
  const chatClanks = $derived(sortChatClanksForFeed(swarmStore.swarmsForChat(store.activeChatId)));

  function isClankOpen(swarmId: string): boolean {
    return (
      store.contextDrawerOpen &&
      store.contextDrawerTab === 'swarm' &&
      swarmStore.selectedSwarmId === swarmId
    );
  }

  // Finished clanks fold into an "N earlier clanks" row so they don't pile up above the live turn.
  const clankGroups = $derived.by(() => {
    const latestId = chatClanks.at(-1)?.id ?? null;
    const visible = [];
    const earlier = [];
    for (const c of chatClanks) {
      if (c.status === 'live' || c.id === latestId || isClankOpen(c.id)) visible.push(c);
      else earlier.push(c);
    }
    return { visible, earlier };
  });

  function toggleClankDrawer(swarmId: string) {
    const alreadyOpen =
      store.contextDrawerOpen &&
      store.contextDrawerTab === 'swarm' &&
      swarmStore.selectedSwarmId === swarmId;
    if (alreadyOpen) {
      store.contextDrawerOpen = false;
      return;
    }
    void swarmStore.selectSwarm(swarmId);
    store.contextDrawerTab = 'swarm';
    store.contextDrawerOpen = true;
  }

  const reduceMotion = prefersReducedMotion();
  const motionMs = (ms: number) => (reduceMotion ? 0 : ms);

  /** Chat id whose cards/rows may animate; set shortly after a switch so history never animates in. */
  let introChatId: string | null = null;
  let introTimer: ReturnType<typeof setTimeout> | null = null;
  function canAnimateIn(chatId: string | null | undefined): boolean {
    return !reduceMotion && Boolean(chatId) && chatId === introChatId && chatId === store.activeChatId;
  }
  function cardIn(chatId: string | null | undefined) {
    return { y: 4, duration: canAnimateIn(chatId) ? 160 : 0 };
  }
  function cardOut(chatId: string | null | undefined) {
    return { duration: !reduceMotion && chatId === store.activeChatId ? 110 : 0 };
  }

  // Only optimistic sends animate: history loads, confirmed swaps and the final reply never do.
  function messageIn(msg: ChatMessage) {
    return { y: 4, duration: msg.pending && canAnimateIn(msg.chat_id) ? 160 : 0 };
  }

  interface PendingRestore {
    chatId: string | null;
    saved: SavedScrollPosition | null;
    lastSeenId: string | undefined;
  }
  let pendingRestore: PendingRestore | null = null;
  let scrollChatId: string | null | undefined = undefined;

  function handleStickState(state: StickToBottomState) {
    showJumpPill = state.showJumpPill;
    leftBottomAtCount = state.pinned ? null : (leftBottomAtCount ?? store.messages.length);
  }

  // `update()` replaces every param, so always pass the full set (including the state callback).
  function stickParams(key: string | null | undefined): StickToBottomParams {
    return {
      contentEl: messagesInnerEl,
      dockEl: composerDockEl,
      key: key ?? null,
      onStateChange: handleStickState
    };
  }

  $effect(() => {
    const el = scrollEl;
    if (!el) return;
    const controller = untrack(() => createStickToBottomController(el, stickParams(null)));
    stick = controller;
    return () => {
      controller.destroy();
      if (stick === controller) stick = null;
    };
  });

  $effect(() => {
    void messagesInnerEl;
    void composerDockEl;
    untrack(() => stick?.update(stickParams(pendingRestore ? null : scrollChatId)));
  });

  // Before the DOM swaps chats: stop persisting under the old key and capture the new chat's saved state.
  $effect.pre(() => {
    const chatId = store.activeChatId;
    untrack(() => {
      if (chatId === scrollChatId) return;
      scrollChatId = chatId;
      pendingRestore = {
        chatId,
        saved: chatId ? getSavedScrollPosition(chatId) : null,
        lastSeenId: chatId ? lastSeenMessageIdByChat.get(chatId) : undefined
      };
      stick?.update(stickParams(null));
      leftBottomAtCount = null;
      activeSelection = null;
      showEarlierClanks = false;
      introChatId = null;
      if (introTimer) clearTimeout(introTimer);
      introTimer = setTimeout(() => {
        introChatId = chatId;
        introTimer = null;
      }, 400);
    });
  });

  $effect(() => () => {
    if (introTimer) clearTimeout(introTimer);
  });

  // Once the switched-to chat has rendered: pin if streaming or anything changed while away,
  // otherwise restore where the reader left an idle chat.
  $effect(() => {
    const chatId = store.activeChatId;
    const msgs = store.messages;
    const last = msgs.at(-1);
    const hasScroller = Boolean(scrollEl);
    untrack(() => {
      const restore = pendingRestore;
      if (restore && restore.chatId === chatId && hasScroller && (msgs.length > 0 || !chatId)) {
        const loaded = !last || last.chat_id === chatId;
        if (loaded) {
          pendingRestore = null;
          const unchanged = Boolean(last) && restore.lastSeenId === last?.id;
          const forcePin =
            isStreaming || !unchanged || !restore.saved || restore.saved.pinned;
          void tick().then(() => {
            if (!stick || store.activeChatId !== chatId) return;
            stick.update(stickParams(chatId));
            if (store.highlightedMessageId) return;
            if (!forcePin && chatId && restore.saved) {
              saveScrollPosition(chatId, restore.saved);
              stick.restoreOrPin(chatId);
            } else {
              stick.restoreOrPin(chatId, { forcePin: true });
            }
          });
        }
      }
      if (chatId && last && last.chat_id === chatId) lastSeenMessageIdByChat.set(chatId, last.id);
    });
  });

  // Follow the user's own message even when they had scrolled up to read history.
  function followOwnSend() {
    void tick().then(() => stick?.scrollToBottom({ smooth: false }));
  }

  // Jump-to-message: scroll the target into view, flash it, then hand the highlight back to the store.
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    const targetId = store.highlightedMessageId;
    const present = targetId ? store.messages.some((m) => m.id === targetId) : false;
    if (!targetId || !present || !scrollEl) return;
    untrack(() => {
      void tick().then(() => {
        const row = scrollEl?.querySelector<HTMLElement>(
          `[data-message-id="${CSS.escape(targetId)}"]`
        );
        if (!row) return;
        stick?.unpin();
        row.scrollIntoView({ block: 'center', behavior: scrollBehavior(true) });
        flashMessageId = targetId;
        if (flashTimer) clearTimeout(flashTimer);
        flashTimer = setTimeout(() => {
          flashMessageId = null;
          flashTimer = null;
        }, 1600);
        store.clearHighlightedMessage();
      });
    });
  });

  $effect(() => () => {
    if (flashTimer) clearTimeout(flashTimer);
  });

  // Polite completion cue for the main chat; stops flagged by the composer/menu read as "stopped".
  let streamWatch: { chatId: string | null; streaming: boolean } = { chatId: null, streaming: false };
  let stopRequestedFor: string | null = null;
  $effect(() => {
    const chatId = store.activeChatId;
    const streaming = isStreaming;
    untrack(() => {
      if (streamWatch.chatId === chatId && streamWatch.streaming && !streaming) {
        completionAnnouncement = stopRequestedFor === chatId ? 'Response stopped' : 'Response complete';
        stopRequestedFor = null;
      } else if (streaming) {
        completionAnnouncement = '';
      }
      streamWatch = { chatId, streaming };
    });
  });

  $effect(() => {
    const onStopRequested = (e: Event) => {
      const detail = (e as CustomEvent<string | null>).detail;
      stopRequestedFor = detail ?? store.activeChatId;
    };
    window.addEventListener('clankers:stop-requested', onStopRequested);
    const offMenu = window.clankers?.onMenuCommand?.((command) => {
      if (command === 'stop-generation') stopRequestedFor = store.activeChatId;
    });
    return () => {
      window.removeEventListener('clankers:stop-requested', onStopRequested);
      offMenu?.();
    };
  });

  /** Keep upward wheel inside nested scrollers (tool output, status panel) from unpinning the transcript. */
  function containNestedWheel(e: WheelEvent) {
    if (e.deltaY >= 0 || !messagesInnerEl) return;
    let el = e.target instanceof HTMLElement ? e.target : null;
    while (el && el !== messagesInnerEl) {
      if (el.scrollTop > 0 && el.scrollHeight > el.clientHeight + 1) {
        const overflowY = getComputedStyle(el).overflowY;
        if (overflowY === 'auto' || overflowY === 'scroll') {
          e.stopPropagation();
          return;
        }
      }
      el = el.parentElement;
    }
  }

  const unseenAssistantCount = $derived(
    leftBottomAtCount === null
      ? 0
      : store.messages.slice(leftBottomAtCount).filter((m) => m.role === 'assistant').length
  );

  const pendingCards = $derived([
    ...store.activeChatPermissions.map((p) => ({
      id: p.id,
      text: `Permission required: ${p.title}`
    })),
    ...store.activeChatApprovals.map((a) => ({
      id: a.id,
      text: `Approval required: ${a.summary}`
    }))
  ]);

  // CHAT-03: announce each pending card exactly once, assertively, wherever the reader is.
  $effect(() => {
    const fresh = pendingCards.filter((c) => !announcedPendingIds.has(c.id));
    if (fresh.length === 0) return;
    for (const c of fresh) announcedPendingIds.add(c.id);
    pendingAnnouncement = fresh.map((c) => c.text).join('. ');
  });

  async function jumpToPendingInput() {
    await tick();
    const card = scrollEl?.querySelector<HTMLElement>('[data-pending-card]');
    if (!card) return;
    card.scrollIntoView({ block: 'center', behavior: scrollBehavior(true) });
    const primary =
      card.querySelector<HTMLElement>('[data-pending-primary]:not(:disabled)') ??
      card.querySelector<HTMLElement>('button:not(:disabled)');
    primary?.focus({ preventScroll: true });
  }

  function handleScrollPillClick() {
    if (hasPendingInput) {
      void jumpToPendingInput();
    } else {
      stick?.scrollToBottom({ smooth: true });
    }
  }

  function handleScroll() {
    if (activeSelection) {
      updateSelectionToolbar();
    }
  }

  function clearSelectionToolbar(clearBrowserSelection = false) {
    activeSelection = null;
    if (clearBrowserSelection && typeof window !== 'undefined') {
      window.getSelection()?.removeAllRanges();
    }
  }

  function findMessageIdForNode(node: Node | null): string | null {
    let cur: Node | null = node;
    while (cur) {
      if (cur instanceof HTMLElement) {
        const msgId = cur.dataset?.messageId;
        if (msgId) return msgId;
      }
      cur = cur.parentNode;
    }
    return null;
  }

  function updateSelectionToolbar() {
    if (!chatColumnEl || !messagesInnerEl || !store.activeChatId) {
      activeSelection = null;
      return;
    }
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
      activeSelection = null;
      return;
    }
    const text = sel.toString().trim();
    if (!text) {
      activeSelection = null;
      return;
    }
    const range = sel.getRangeAt(0);
    const common = range.commonAncestorContainer;
    if (!messagesInnerEl.contains(common)) {
      activeSelection = null;
      return;
    }
    // Ignore selections inside edit textareas/inputs
    const anchorEl =
      sel.anchorNode instanceof HTMLElement ? sel.anchorNode : sel.anchorNode?.parentElement;
    if (anchorEl?.closest('textarea, input, button')) {
      activeSelection = null;
      return;
    }

    const rect = range.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) {
      activeSelection = null;
      return;
    }

    const colRect = chatColumnEl.getBoundingClientRect();
    // Hide if selection has scrolled outside the visible chat column
    if (rect.bottom < colRect.top + 44 || rect.top > colRect.bottom - 80) {
      activeSelection = null;
      return;
    }

    const pos = computeSelectionPopoverPosition(rect, colRect, { width: 176, height: 36 });
    activeSelection = {
      text,
      sourceMessageId: findMessageIdForNode(range.startContainer),
      top: pos.top,
      left: pos.left
    };
  }

  // Show/reposition only once a selection gesture ends (mouseup/keyup), so the toolbar doesn't chase
  // the cursor mid-drag; selectionchange only hides it when the selection collapses or leaves the transcript.
  $effect(() => {
    const onSelectionChange = () => {
      if (!activeSelection) return;
      const sel = window.getSelection();
      const inside =
        sel && !sel.isCollapsed && sel.rangeCount > 0 && messagesInnerEl?.contains(sel.getRangeAt(0).commonAncestorContainer);
      if (!inside) activeSelection = null;
    };
    // Defer past the `click` that ends the drag, or the freshly mounted toolbar reads it as an outside click.
    let mouseupTimer: ReturnType<typeof setTimeout> | null = null;
    const onMouseUp = () => {
      if (mouseupTimer) clearTimeout(mouseupTimer);
      mouseupTimer = setTimeout(() => {
        mouseupTimer = null;
        updateSelectionToolbar();
      }, 0);
    };
    const onKeyUp = () => {
      updateSelectionToolbar();
    };
    const onResize = () => {
      if (activeSelection) updateSelectionToolbar();
    };
    document.addEventListener('selectionchange', onSelectionChange);
    document.addEventListener('mouseup', onMouseUp);
    document.addEventListener('keyup', onKeyUp);
    window.addEventListener('resize', onResize);
    return () => {
      if (mouseupTimer) clearTimeout(mouseupTimer);
      document.removeEventListener('selectionchange', onSelectionChange);
      document.removeEventListener('mouseup', onMouseUp);
      document.removeEventListener('keyup', onKeyUp);
      window.removeEventListener('resize', onResize);
    };
  });

  function handleQuoteSelection() {
    if (!activeSelection) return;
    const { text, sourceMessageId } = activeSelection;
    clearSelectionToolbar(true);
    store.quoteSelectionToComposer(text, sourceMessageId);
  }

  function handleStartSideChatFromSelection() {
    if (!activeSelection) return;
    const { text, sourceMessageId } = activeSelection;
    clearSelectionToolbar(true);
    store.startSideChat(text, sourceMessageId);
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    const files = e.dataTransfer?.files;
    if (files && files.length > 0) {
      void composerRef?.addFiles(files);
    }
  }

  function openScreenshotLightbox(shot: BrowserScreenshot) {
    store.lightboxAttachment = {
      id: shot.id,
      filename: shot.filename,
      original_name: shot.title || shot.filename,
      mime: 'image/png',
      size: 0,
      url: shot.url,
      is_image: true,
      created_at: shot.created_at
    };
  }
</script>

{#snippet liveStatus()}
  <StreamingStatusRow
    label={store.streamingStatusLabel}
    startedAt={store.streamingStartedAt ?? Date.now()}
    toolCalls={store.streamingToolCalls}
    thoughts={store.streamingThoughts}
    {hasPendingInput}
    onJumpToPending={() => void jumpToPendingInput()}
  />
{/snippet}

<!-- svelte-ignore a11y_no_static_element_interactions -->
<section
  bind:this={workspaceEl}
  class="chat-workspace"
  aria-label="Chat workspace"
  ondragover={(e) => {
    e.preventDefault();
    dragOver = true;
  }}
  ondragleave={(e) => {
    if (e.currentTarget === e.target) dragOver = false;
  }}
  ondrop={handleDrop}
>
  <div class="chat-column" bind:this={chatColumnEl}>
    {#if activeSelection}
      <SelectionToolbar
        top={activeSelection.top}
        left={activeSelection.left}
        onQuote={handleQuoteSelection}
        onSideChat={handleStartSideChatFromSelection}
        onDismiss={() => clearSelectionToolbar(true)}
      />
    {/if}
    <div class="sr-only" aria-live="assertive" aria-atomic="true">{pendingAnnouncement}</div>
    <div class="sr-only" aria-live="polite" aria-atomic="true">{completionAnnouncement}</div>
    {#if dragOver}
      <div class="drop-overlay">
        <Upload size={26} />
        <span>Drop files or images to attach</span>
      </div>
    {/if}

    {#if trayApprovals.length > 0}
      <div class="approval-tray" role="region" aria-label="Pending external approvals">
        <div class="approval-tray-inner">
          {#each trayApprovals as appr (appr.id)}
            <ApprovalCard approval={appr} compact />
          {/each}
        </div>
      </div>
    {/if}

    {#if !chat && store.restoringChat}
      <div class="restoring-shell" role="status" aria-live="polite" aria-label="Loading chat">
        <Loader2 size={18} class="restoring-spin" aria-hidden="true" />
        <span>Loading chat…</span>
      </div>
    {:else if !chat}
      <div class="empty-shell">
        <div class="empty-inner">
          {#if !emblemFailed}
            <img
              class="empty-emblem"
              src="./icon.png"
              alt=""
              aria-hidden="true"
              width="52"
              height="52"
              draggable="false"
              onerror={() => (emblemFailed = true)}
            />
          {/if}
          <h1 class="empty-title">What would you like to work on?</h1>
          {#if activeProject}
            <div class="empty-repo-badge">
              <Folder size={13} />
              <span>{activeProject.name}</span>
            </div>
          {/if}
          <ChatComposer bind:this={composerRef} placeholder="Ask anything…" autofocus />
        </div>
      </div>
    {:else}
      <div
        bind:this={scrollEl}
        class="messages-scroll"
        onscroll={handleScroll}
      >
        <header class="chat-header" aria-label="Active chat header">
          <!-- The live status row is this surface's single animated busy indicator while streaming. -->
          <ChatStatusIcon status={sessionStatus} seed={chat.id} size={16} still={isStreaming} />
          <h1 class="chat-header-title" title={chat.title}>{chat.title}</h1>
        </header>

        <div class="messages-body">
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="messages-inner" bind:this={messagesInnerEl} onwheel={containNestedWheel}>
            {#each store.messages as msg (msg.id)}
              <div class="msg-slot" in:fly={messageIn(msg)}>
                <MessageItem
                  message={msg}
                  isLastAssistant={msg.id === lastAssistantId}
                  isLastUser={msg.id === lastUserId}
                  turnStartedAt={turnStartById.get(msg.id) ?? null}
                  highlighted={msg.id === flashMessageId}
                  contentOverride={activeQuestionOptions?.messageId === msg.id
                    ? activeQuestionOptions.remainingMarkdown
                    : null}
                />
              </div>
            {/each}

            {#if streamingShell}
              <div class="msg-slot" in:fly|global={cardIn(streamingShell.chat_id)}>
                <MessageItem
                  message={streamingShell}
                  streaming
                  {hasPendingInput}
                  streamingFooter={liveStatus}
                />
              </div>
            {/if}

            {#if store.activeChatPermissions.length > 0}
              <div class="inline-cards" role="group" aria-label="Pending permission requests">
                {#each store.activeChatPermissions as perm (perm.id)}
                  <div in:fly|global={cardIn(perm.chat_id)} out:fade|global={cardOut(perm.chat_id)}>
                    <PermissionCard permission={perm} />
                  </div>
                {/each}
              </div>
            {/if}

            {#if store.activeChatApprovals.length > 0}
              <div class="inline-cards" role="group" aria-label="Pending approval requests">
                {#each store.activeChatApprovals as appr (appr.id)}
                  <div in:fly|global={cardIn(appr.chat_id)} out:fade|global={cardOut(appr.chat_id)}>
                    <ApprovalCard approval={appr} />
                  </div>
                {/each}
              </div>
            {/if}

            {#if store.activeChatScreenshots.length > 0}
              <section class="screenshots-section" aria-label="Captured browser screenshots">
                <div class="screenshots-hdr">
                  <Camera size={13} />
                  <span>Browser screenshots ({store.activeChatScreenshots.length})</span>
                </div>
                <div class="screenshots-grid">
                  {#each store.activeChatScreenshots as shot (shot.id)}
                    <div class="shot-card">
                      <button
                        type="button"
                        class="shot-img-btn"
                        onclick={() => openScreenshotLightbox(shot)}
                        aria-label={`Preview screenshot ${shot.title || shot.filename}`}
                      >
                        <img
                          src={resolveAttachmentUrl(shot.url)}
                          alt={shot.title || shot.page_url}
                          loading="lazy"
                        />
                      </button>
                      <div class="shot-meta">
                        <span class="shot-title" title={shot.title || shot.page_url}>
                          {shot.title || shot.filename}
                        </span>
                        {#if shot.page_url}
                          <a
                            class="shot-url"
                            href={shot.page_url}
                            target="_blank"
                            rel="noopener noreferrer"
                            title={shot.page_url}
                          >
                            <ExternalLink size={10} />
                            <span>{shot.page_url}</span>
                          </a>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>
              </section>
            {/if}

            {#if activePlan.length > 0}
              <!-- Collapses (rather than vanishing) at chat:done so a pinned transcript glides instead of jumping. -->
              <div out:slide|global={{ duration: canAnimateIn(store.activeChatId) ? 180 : 0 }}>
                <TaskPlanCard entries={activePlan} live={isStreaming} />
              </div>
            {/if}

            {#if chatClanks.length > 0}
              {@const earlierCount = clankGroups.earlier.length}
              <div class="inline-cards" role="region" aria-label="Clanks">
                {#if earlierCount > 0}
                  <button
                    type="button"
                    class="earlier-clanks-toggle"
                    class:expanded={showEarlierClanks}
                    aria-expanded={showEarlierClanks}
                    onclick={() => (showEarlierClanks = !showEarlierClanks)}
                  >
                    <ChevronRight size={12} class="earlier-chevron" aria-hidden="true" />
                    <span>{earlierCount} earlier {earlierCount === 1 ? 'clank' : 'clanks'}</span>
                  </button>
                  {#if showEarlierClanks}
                    {#each clankGroups.earlier as clank (clank.id)}
                      <div in:fly|global={{ y: 4, duration: motionMs(160) }}>
                        <ClankLaunchCard
                          swarm={clank}
                          snapshot={swarmStore.snapshot?.meta.id === clank.id ? swarmStore.snapshot : null}
                          isOpen={isClankOpen(clank.id)}
                          attentionCount={swarmStore.attentionCountForSwarm(clank.id)}
                          onToggle={() => toggleClankDrawer(clank.id)}
                        />
                      </div>
                    {/each}
                  {/if}
                {/if}
                {#each clankGroups.visible as clank (clank.id)}
                  <div in:fly|global={cardIn(clank.chat_id)}>
                    <ClankLaunchCard
                      swarm={clank}
                      snapshot={swarmStore.snapshot?.meta.id === clank.id ? swarmStore.snapshot : null}
                      isOpen={isClankOpen(clank.id)}
                      attentionCount={swarmStore.attentionCountForSwarm(clank.id)}
                      onToggle={() => toggleClankDrawer(clank.id)}
                    />
                  </div>
                {/each}
              </div>
            {/if}
          </div>
        </div>

        <div class="composer-dock" bind:this={composerDockEl}>
          {#if showJumpPill}
            <button
              type="button"
              transition:fly={{ y: 6, duration: motionMs(140) }}
              class="scroll-to-bottom-btn"
              class:needs-input={hasPendingInput}
              onclick={handleScrollPillClick}
              aria-label={hasPendingInput
                ? 'Agent needs your approval. Jump to the pending request'
                : unseenAssistantCount > 0
                  ? `${unseenAssistantCount} new ${unseenAssistantCount === 1 ? 'message' : 'messages'}. Scroll to latest`
                  : 'Scroll to latest messages'}
            >
              {#if hasPendingInput}
                <span aria-hidden="true">⚠</span>
                <span>Needs your approval</span>
                <ArrowDown size={14} aria-hidden="true" />
              {:else}
                <ArrowDown size={14} aria-hidden="true" />
                {#if unseenAssistantCount > 0}
                  <span>{unseenAssistantCount} new</span>
                {:else if isStreaming}
                  <span>New messages</span>
                {:else}
                  <span>Latest</span>
                {/if}
              {/if}
            </button>
          {/if}
          <div class="composer-dock-inner">
            {#if !activeQuestionOptions && dismissedSuggestionCount > 0 && lastQuestionOptions}
              {@const restoreId = lastQuestionOptions.messageId}
              <button
                type="button"
                class="suggestions-restore-chip"
                onclick={() => restoreQuestionOptions(restoreId)}
                aria-label={`Show ${dismissedSuggestionCount} suggested answers again`}
              >
                <Sparkles size={12} aria-hidden="true" />
                <span>{dismissedSuggestionCount} suggested {dismissedSuggestionCount === 1 ? 'answer' : 'answers'}</span>
              </button>
            {/if}
            {#if activeQuestionOptions}
              <div in:fly|global={cardIn(chat.id)}>
              <QuestionOptionsCard
                messageId={activeQuestionOptions.messageId}
                questions={activeQuestionOptions.questions}
                incomingOutcome={store.questionSideChatOutcome?.messageId ===
                activeQuestionOptions.messageId
                  ? store.questionSideChatOutcome
                  : null}
                onSubmit={(replyText) =>
                  submitQuestionOptions(activeQuestionOptions.messageId, replyText)
                }
                onDismiss={() => dismissQuestionOptions(activeQuestionOptions.messageId)}
                onOutcomeConsumed={(seq) => store.clearQuestionSideChatOutcome(seq)}
                onSideChat={(payload) =>
                  store.startQuestionSideChat({
                    messageId: activeQuestionOptions.messageId,
                    ...payload
                  })
                }
              />
              </div>
            {/if}
            <ChatComposer bind:this={composerRef} placeholder="Reply..." onSent={followOwnSend} />
          </div>
        </div>
      </div>
    {/if}
  </div>

  {#if store.contextDrawerOpen}
    <ResizeHandle
      label="Resize Context and Diff panel"
      side="right"
      value={store.contextDrawerWidth}
      min={DRAWER_MIN_WIDTH}
      max={DRAWER_MAX_WIDTH}
      defaultValue={DRAWER_DEFAULT_WIDTH}
      getEffectiveMax={() => {
        const containerW = workspaceEl?.clientWidth ?? window.innerWidth;
        return Math.min(
          DRAWER_MAX_WIDTH,
          Math.max(DRAWER_MIN_WIDTH, containerW - MIN_MAIN_WIDTH)
        );
      }}
      onChange={(w) => store.setContextDrawerWidth(w, false)}
      onCommit={(w) => store.setContextDrawerWidth(w, true)}
    />
    <ContextDrawer />
  {/if}
</section>

<style>
  .chat-workspace {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    overflow: hidden;
  }

  .chat-column {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    position: relative;
    overflow: hidden;
  }

  .approval-tray {
    padding: 8px 16px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    max-height: 260px;
    overflow-y: auto;
    overflow-x: hidden;
    flex-shrink: 0;
  }

  .approval-tray-inner {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .restoring-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--text-secondary);
    font-size: 13px;
  }

  .restoring-shell :global(.restoring-spin) {
    animation: restoring-spin 0.9s linear infinite;
  }

  @keyframes restoring-spin {
    to {
      transform: rotate(360deg);
    }
  }

  .chat-header {
    position: sticky;
    top: 0;
    z-index: 15;
    height: 44px;
    flex-shrink: 0;
    min-width: 0;
    padding: 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    gap: 8px;
    background: var(--bg-chat);
  }

  .chat-header-title {
    margin: 0;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: -0.015em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .drop-overlay {
    position: absolute;
    inset: 12px;
    border-radius: 12px;
    border: 2px dashed var(--accent-color);
    background: color-mix(in srgb, var(--bg-chat) 88%, transparent);
    backdrop-filter: blur(4px);
    color: var(--text-strong);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    font-size: 14px;
    font-weight: 500;
    z-index: 50;
    pointer-events: none;
  }

  .empty-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .empty-inner {
    width: 100%;
    max-width: 680px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .empty-emblem {
    align-self: center;
    width: 52px;
    height: 52px;
    border-radius: 14px;
    object-fit: cover;
    margin-bottom: -2px;
    box-shadow:
      0 0 0 1px color-mix(in srgb, #d99b52 35%, transparent),
      0 0 18px -4px color-mix(in srgb, #d99b52 45%, transparent),
      0 6px 16px -8px rgba(0, 0, 0, 0.5);
    user-select: none;
  }

  .empty-title {
    margin: 0;
    text-align: center;
    font-size: 24px;
    font-weight: 600;
    color: var(--text-strong);
    letter-spacing: -0.02em;
  }

  .empty-repo-badge {
    align-self: center;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 12px;
  }

  .messages-scroll {
    flex: 1;
    min-height: 0;
    min-width: 0;
    overflow-y: auto;
    overflow-x: hidden;
    overscroll-behavior-x: none;
    display: flex;
    flex-direction: column;
  }

  .messages-body {
    flex: 1 0 auto;
    min-width: 0;
    padding: 10px 20px 14px;
  }

  .messages-inner {
    width: 100%;
    max-width: 760px;
    min-width: 0;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }

  .msg-slot {
    min-width: 0;
    max-width: 100%;
  }

  /* 20px between turns, ~8px between rows within a turn. */
  .msg-slot:not(:first-child) :global(.msg-row.user) {
    padding-top: 20px;
  }

  .earlier-clanks-toggle {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
    padding: 2px 8px 2px 4px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-family: inherit;
    font-size: 12px;
    cursor: pointer;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .earlier-clanks-toggle:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .earlier-clanks-toggle:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .earlier-clanks-toggle :global(.earlier-chevron) {
    transition: transform var(--motion-base, 180ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .earlier-clanks-toggle.expanded :global(.earlier-chevron) {
    transform: rotate(90deg);
  }

  .inline-cards {
    min-width: 0;
    max-width: 100%;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 4px 0;
  }

  .screenshots-section {
    min-width: 0;
    max-width: 100%;
    margin-top: 14px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .screenshots-hdr {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .screenshots-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 10px;
  }

  .shot-card {
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }

  .shot-img-btn {
    padding: 0;
    border: none;
    background: var(--bg-chat);
    cursor: pointer;
    overflow: hidden;
    aspect-ratio: 16 / 10;
  }

  .shot-img-btn img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .shot-meta {
    padding: 7px 9px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .shot-title {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shot-url {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    color: var(--accent-text);
    text-decoration: none;
    overflow: hidden;
  }

  .shot-url span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .composer-dock {
    position: sticky;
    bottom: 0;
    z-index: 25;
    padding: 6px 20px 12px;
    flex-shrink: 0;
    min-width: 0;
    background: linear-gradient(
      to bottom,
      color-mix(in srgb, var(--bg-chat) 0%, transparent) 0%,
      var(--bg-chat) 14px
    );
  }

  .scroll-to-bottom-btn {
    position: absolute;
    top: -34px;
    left: 50%;
    transform: translateX(-50%);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    min-width: 30px;
    padding: 0 10px;
    border-radius: 999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    font-size: 12px;
    font-weight: 500;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.28);
    cursor: pointer;
    z-index: 30;
    transition:
      background-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1)),
      border-color var(--motion-fast, 120ms) var(--ease-out, cubic-bezier(0.2, 0.8, 0.2, 1));
  }

  .scroll-to-bottom-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 2px;
  }

  .scroll-to-bottom-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    border-color: var(--accent-border);
  }

  /* The soft token is translucent, so layer it over an opaque fill to keep text legible over messages. */
  .scroll-to-bottom-btn.needs-input,
  .scroll-to-bottom-btn.needs-input:hover {
    background-color: var(--bg-elevated);
    background-image: linear-gradient(var(--warning-soft), var(--warning-soft));
    border-color: var(--warning-border);
    color: var(--warning);
    font-weight: 600;
  }

  .suggestions-restore-chip {
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--accent-border);
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .suggestions-restore-chip:hover {
    background: var(--bg-surface-hover);
  }

  .composer-dock-inner {
    width: 100%;
    max-width: 760px;
    min-width: 0;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
</style>
