<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import {
    GitBranch,
    ChevronDown,
    ChevronUp,
    CheckCircle2,
    ArrowLeft,
    RotateCcw,
    X,
    Plus,
    Smile,
    Reply,
    Copy,
    MoreHorizontal,
    FileText,
    ArrowDown,
    Upload,
    RefreshCw,
    Pencil,
    Trash2,
    Square,
    MessageSquare,
    Send
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import TypingDots from './TypingDots.svelte';
  import ThreadComposer from './ThreadComposer.svelte';
  import DecisionsPanel from './DecisionsPanel.svelte';
  import HandoffCard from './HandoffCard.svelte';
  import StatusUpdateCard from './StatusUpdateCard.svelte';
  import DecisionNeededCard from './DecisionNeededCard.svelte';
  import ThreadSummaryCard from './ThreadSummaryCard.svelte';
  import ArtifactCard from './ArtifactCard.svelte';
  import SelectionCommentBar from './SelectionCommentBar.svelte';
  import { store } from '../stores/app.svelte';
  import { resolveAttachmentUrl } from '../api';
  import {
    formatClockTime,
    formatMessageTimestamp,
    renderThreadMarkdown,
    handleMarkdownClickEvent,
    stripAcpActivityMarkers
  } from '../markdown';
  import { formatModelBadge, type ModelBadge } from '../models';
  import type { ThreadMessage } from '../types';

  let paneEl: HTMLElement | undefined = $state();
  let scrollEl: HTMLDivElement | undefined = $state();
  let switcherOpen = $state(false);
  let creatingNew = $state(false);
  let newSideTitle = $state('');
  let newSideTopic = $state('');
  let creatingSideBusy = $state(false);

  let decisionOpen = $state(false);
  let decisionDraft = $state('');
  let resolutionDraft = $state('');
  let resolvingBusy = $state(false);

  let editingTitle = $state(false);
  let titleDraft = $state('');

  let anchorCollapsed = $state(false);

  let editingMsgId = $state<string | null>(null);
  let editingMsgDraft = $state('');
  let msgMenu = $state<{ msg: ThreadMessage; x: number; y: number } | null>(null);
  let dragOver = $state(false);
  let isNearBottom = $state(true);
  let isScrolling = $state(false);
  let scrollHideTimer: ReturnType<typeof setTimeout> | null = null;
  let suppressScrollIndicatorUntil = 0;
  let lastPaneId: string | null = null;

  const quickEmojis = ['👍', '🔥', '✅', '👀', '🎉'];

  const sideThread = $derived(store.activeSideThread);
  const decisionThread = $derived(store.activeDecisionThread);
  const activeDecision = $derived(store.activeDecision);
  const isDecisionMode = $derived(decisionThread !== null && activeDecision !== null);
  const activePaneThread = $derived(isDecisionMode ? decisionThread : sideThread);
  const activeMessages = $derived(
    isDecisionMode
      ? store.decisionMessages.filter(
          (m) =>
            !(
              m.sender_type === 'system' &&
              m.content.trim().startsWith('Decision sub-chat opened for:')
            )
        )
      : store.sideThreadMessages
  );
  const activeThinkingBot = $derived(
    isDecisionMode ? store.activeDecisionThinkingBot : store.activeSideThreadThinkingBot
  );
  const activeStreamingText = $derived(
    isDecisionMode ? store.activeDecisionStreamingText : store.activeSideThreadStreamingText
  );
  const cleanActiveStreamingText = $derived(stripAcpActivityMarkers(activeStreamingText));
  const parentThread = $derived(store.activeThread);
  const botById = $derived(new Map(store.bots.map((b) => [b.id, b])));
  const activeMsgById = $derived(new Map(activeMessages.map((m) => [m.id, m])));
  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const isStreaming = $derived(
    activePaneThread !== null &&
      (store.isThreadStreaming(activePaneThread.id) || activeThinkingBot !== null)
  );

  const sideDecisions = $derived.by(() => {
    if (!sideThread) return [];
    const bySide = store.threadDecisions.filter((d) => d.side_thread_id === sideThread.id);
    if (bySide.length > 0) return bySide;
    if (sideThread.parent_message_id) {
      return store.threadDecisions.filter(
        (d) => d.source_message_id === sideThread.parent_message_id
      );
    }
    return [];
  });

  const anchoredMessage = $derived.by(() => {
    const parentMsgId = sideThread?.parent_message_id;
    if (!parentMsgId) return null;
    return store.threadMessages.find((m) => m.id === parentMsgId) ?? null;
  });

  $effect(() => {
    const id = activePaneThread?.id ?? null;
    titleDraft = sideThread?.title ?? '';
    editingTitle = false;
    if (id !== lastPaneId) {
      lastPaneId = id;
      editingMsgId = null;
      switcherOpen = false;
      creatingNew = false;
      decisionOpen = false;
      decisionDraft = '';
      resolutionDraft = activeDecision
        ? untrack(() => store.getDraft(`dec-resolve:${activeDecision.id}`)) ||
          activeDecision.resolution ||
          ''
        : '';
      anchorCollapsed = false;
      isNearBottom = true;
      if (scrollEl) {
        requestAnimationFrame(() => {
          if (scrollEl) {
            suppressScrollIndicatorUntil = performance.now() + 120;
            scrollEl.scrollTop = scrollEl.scrollHeight;
          }
        });
      }
    }
  });

  function handleSideSelectionQuote(selectedText: string, anchorEl: HTMLElement | null) {
    const msgId = anchorEl?.closest<HTMLElement>('[data-msg-id]')?.dataset.msgId;
    const msg = msgId ? (activeMsgById.get(msgId) ?? null) : null;
    store.quoteIntoChat(isDecisionMode ? 'decision' : 'side', selectedText, {
      replyThreadMessage: msg
    });
  }

  function handleScroll() {
    if (!scrollEl) return;
    const distance = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
    isNearBottom = distance < 80;
    if (performance.now() >= suppressScrollIndicatorUntil) {
      isScrolling = true;
      if (scrollHideTimer !== null) clearTimeout(scrollHideTimer);
      scrollHideTimer = setTimeout(() => {
        isScrolling = false;
        scrollHideTimer = null;
      }, 900);
    }
  }

  function scrollToBottom(smooth = true) {
    if (!scrollEl) return;
    isNearBottom = true;
    scrollEl.scrollTo({
      top: scrollEl.scrollHeight,
      behavior: smooth ? 'smooth' : 'auto'
    });
  }

  let scrollRaf: number | null = null;
  function scheduleScrollToBottom() {
    if (scrollRaf !== null) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = null;
      if (scrollEl && isNearBottom) {
        suppressScrollIndicatorUntil = performance.now() + 120;
        scrollEl.scrollTop = scrollEl.scrollHeight;
      }
    });
  }

  onDestroy(() => {
    if (scrollRaf !== null) cancelAnimationFrame(scrollRaf);
    if (scrollHideTimer !== null) clearTimeout(scrollHideTimer);
  });

  $effect(() => {
    void activeMessages.length;
    void activeStreamingText;
    void activeThinkingBot;
    if (scrollEl && isNearBottom) {
      scheduleScrollToBottom();
    }
  });

  function handleMarkdownClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenUrl: (href, openExternal) => {
        if (openExternal) {
          void store.openExternalUrl(href);
        } else {
          store.openUrlInViewer(href);
        }
      }
    });
  }

  function getBotModelBadge(
    botId?: string | null,
    fallbackProvider?: string | null
  ): ModelBadge | null {
    const bot = botId ? botById.get(botId) : null;
    if (bot) {
      return formatModelBadge(bot, store.settings, store.providerModels);
    }
    if (fallbackProvider) {
      return formatModelBadge(
        { provider: fallbackProvider, model: null },
        store.settings,
        store.providerModels
      );
    }
    return null;
  }

  function isCompactWithPrev(idx: number): boolean {
    if (idx === 0) return false;
    const prev = activeMessages[idx - 1];
    const curr = activeMessages[idx];
    if (!prev || !curr) return false;
    if (curr.sender_type === 'system' || prev.sender_type === 'system') return false;
    if (curr.reply_to_id) return false;
    if (prev.sender_type !== curr.sender_type) return false;
    if (prev.sender_bot_id !== curr.sender_bot_id) return false;
    if (prev.sender_name !== curr.sender_name) return false;
    const diff = new Date(curr.created_at).getTime() - new Date(prev.created_at).getTime();
    return diff >= 0 && diff < 1000 * 60 * 5;
  }

  function shouldShowDaySep(idx: number): boolean {
    if (idx === 0) return true;
    const prev = activeMessages[idx - 1];
    const curr = activeMessages[idx];
    const d1 = new Date(prev.created_at);
    const d2 = new Date(curr.created_at);
    return (
      d1.getFullYear() !== d2.getFullYear() ||
      d1.getMonth() !== d2.getMonth() ||
      d1.getDate() !== d2.getDate()
    );
  }

  function findReplySource(replyId: string | null): ThreadMessage | null {
    if (!replyId) return null;
    return activeMsgById.get(replyId) ?? null;
  }

  function openMsgMenu(x: number, y: number, msg: ThreadMessage) {
    switcherOpen = false;
    decisionOpen = false;
    msgMenu = {
      msg,
      x: Math.max(8, Math.min(x, window.innerWidth - 230)),
      y: Math.max(8, Math.min(y, window.innerHeight - 290))
    };
  }

  function startEditMsg(msg: ThreadMessage) {
    msgMenu = null;
    editingMsgId = msg.id;
    editingMsgDraft = msg.content;
  }

  async function saveEditMsg(msg: ThreadMessage) {
    const trimmed = editingMsgDraft.trim();
    editingMsgId = null;
    if (trimmed && trimmed !== msg.content) {
      if (isDecisionMode) {
        await store.editDecisionMessage(msg.id, trimmed);
      } else {
        await store.editSideThreadMessage(msg.id, trimmed);
      }
    }
  }

  async function submitResolveDecision() {
    if (!activeDecision || resolvingBusy) return;
    const targetDecisionId = activeDecision.id;
    resolvingBusy = true;
    try {
      await store.resolveDecision(targetDecisionId, resolutionDraft.trim() || 'Resolved');
      store.setDraft(`dec-resolve:${targetDecisionId}`, '');
      resolutionDraft = '';
    } finally {
      resolvingBusy = false;
    }
  }

  async function handleReopenDecision() {
    if (!activeDecision || resolvingBusy) return;
    resolvingBusy = true;
    try {
      await store.reopenDecision(activeDecision.id);
    } finally {
      resolvingBusy = false;
    }
  }

  function jumpToPaneMessage(msgId: string) {
    if (!scrollEl || !msgId) return;
    const el = scrollEl.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(msgId)}"]`);
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' });
    }
  }

  async function saveTitle() {
    if (!sideThread) return;
    editingTitle = false;
    const next = titleDraft.trim();
    if (next && next !== sideThread.title) {
      await store.updateThread(sideThread.id, { title: next });
      store.showToast('Side thread renamed');
    } else {
      titleDraft = sideThread.title;
    }
  }

  async function submitNewSideThread() {
    if (!parentThread || creatingSideBusy) return;
    const title = newSideTitle.trim();
    if (!title) return;
    creatingSideBusy = true;
    try {
      await store.createSideThread(parentThread.id, {
        title,
        topic: newSideTopic.trim() || undefined
      });
      newSideTitle = '';
      newSideTopic = '';
      creatingNew = false;
      switcherOpen = false;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create side thread');
    } finally {
      creatingSideBusy = false;
    }
  }

  async function submitDecision() {
    if (!sideThread || store.postingDecision) return;
    try {
      await store.postSideThreadDecision(decisionDraft.trim());
      decisionDraft = '';
      decisionOpen = false;
    } catch {
      // toast already shown by store
    }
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
      await store.uploadDroppedFiles(
        e.dataTransfer.files,
        isDecisionMode ? 'decision' : 'side-thread'
      );
    }
  }
</script>

<svelte:window
  onclick={() => {
    switcherOpen = false;
    msgMenu = null;
  }}
  onkeydowncapture={(e) => {
    if (e.key !== 'Escape') return;
    if (msgMenu || switcherOpen || decisionOpen) {
      e.preventDefault();
      e.stopPropagation();
      msgMenu = null;
      switcherOpen = false;
      creatingNew = false;
      decisionOpen = false;
    }
  }}
/>

{#if activePaneThread}
  <aside
    bind:this={paneEl}
    class="side-pane"
    role="region"
    aria-label={isDecisionMode && activeDecision
      ? `Decision thread: ${activeDecision.title}`
      : 'Side Thread'}
    ondragover={handleDragOver}
    ondragleave={handleDragLeave}
    ondrop={handleDrop}
  >
    <SelectionCommentBar
      container={paneEl}
      label="Quote in chat"
      icon="quote"
      onCommentSelection={handleSideSelectionQuote}
    />
    {#if dragOver}
      <div class="drop-overlay">
        <div class="drop-box">
          <Upload size={20} />
          <span>Drop files to attach</span>
        </div>
      </div>
    {/if}

    {#if isDecisionMode && activeDecision && decisionThread}
      {@const isDecResolved = activeDecision.status === 'resolved'}
      <!-- Decision Sub-Chat Header -->
      <header class="side-header decision-header">
        <div class="decision-breadcrumb-row">
          {#if sideThread}
            <button
              type="button"
              class="back-breadcrumb-btn"
              onclick={() => store.closeDecisionSubChat()}
            >
              <ArrowLeft size={13} />
              <span>Back to Side Thread</span>
            </button>
          {:else}
            <span class="side-badge">
              <MessageSquare size={12} aria-hidden="true" />
              <span>Decision Thread</span>
            </span>
          {/if}

          <button
            type="button"
            class="side-close-btn"
            onclick={() => store.closeDecisionSubChat()}
            title="Close decision thread (Esc)"
            aria-label="Close decision thread"
          >
            <X size={16} />
          </button>
        </div>

        <div class="decision-title-row">
          <span class="decision-status-icon" aria-hidden="true">
            {#if isDecResolved}
              <CheckCircle2 size={14} />
            {:else}
              <span class="decision-open-dot"></span>
            {/if}
          </span>
          <h3 class="decision-heading selectable">{activeDecision.title}</h3>
          <span class="decision-state-label">
            {isDecResolved ? 'Resolved' : 'Open'}
          </span>
        </div>

        {#if activeDecision.summary}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="decision-summary-line md-content selectable" onclick={handleMarkdownClick}>
            {@html renderThreadMarkdown(
              stripAcpActivityMarkers(activeDecision.summary),
              knownBotNames
            )}
          </div>
        {/if}

        {#if isDecResolved}
          <div class="resolution-banner">
            <div class="resolution-banner-body">
              <div class="resolution-banner-head">
                <span>Resolution</span>
              </div>
              <p class="resolution-banner-text selectable">
                {activeDecision.resolution || 'Marked as resolved.'}
              </p>
            </div>
            <button
              type="button"
              class="reopen-decision-btn"
              disabled={resolvingBusy}
              onclick={handleReopenDecision}
            >
              <RotateCcw size={12} />
              <span>Reopen</span>
            </button>
          </div>
        {:else}
          <form
            class="resolve-bar"
            onsubmit={(e) => {
              e.preventDefault();
              submitResolveDecision();
            }}
          >
            <input
              type="text"
              class="resolve-input selectable"
              aria-label="Final decision or resolution"
              placeholder="Record final decision / resolution…"
              bind:value={resolutionDraft}
              oninput={() => {
                if (activeDecision) {
                  store.setDraft(`dec-resolve:${activeDecision.id}`, resolutionDraft);
                }
              }}
              disabled={resolvingBusy}
            />
            <button
              type="submit"
              class="mark-resolved-btn"
              disabled={resolvingBusy}
            >
              <CheckCircle2 size={13} />
              <span>{resolvingBusy ? 'Saving…' : 'Mark Resolved'}</span>
            </button>
          </form>
        {/if}
      </header>
    {:else if sideThread}
    <!-- Header -->
    <header class="side-header">
      <div class="side-header-top">
        <div class="side-badge-row">
          <span class="side-badge">
            <GitBranch size={12} />
            <span>Side Thread</span>
          </span>

          <div class="switcher-anchor">
            <button
              class="switcher-btn"
              onclick={(e) => {
                e.stopPropagation();
                decisionOpen = false;
                msgMenu = null;
                switcherOpen = !switcherOpen;
                if (!switcherOpen) creatingNew = false;
              }}
              title="Switch side thread"
            >
              <span>{store.sideThreads.length}</span>
              <ChevronDown size={13} />
            </button>

            {#if switcherOpen}
              <div
                class="side-popover"
                role="dialog"
                tabindex="-1"
                onclick={(e) => e.stopPropagation()}
                onkeydown={(e) => {
                  if (e.key === 'Escape') {
                    e.preventDefault();
                    e.stopPropagation();
                    switcherOpen = false;
                  }
                }}
              >
                <div class="sp-head">
                  <span>Side Threads ({store.sideThreads.length})</span>
                  <button
                    class="sp-new-toggle"
                    onclick={() => (creatingNew = !creatingNew)}
                  >
                    <Plus size={12} />
                    <span>New</span>
                  </button>
                </div>

                {#if creatingNew}
                  <div class="sp-create-form">
                    <!-- svelte-ignore a11y_autofocus -->
                    <input
                      class="sp-input selectable"
                      autofocus
                      placeholder="Side thread title..."
                      bind:value={newSideTitle}
                      onkeydown={(e) => {
                        if (e.key === 'Enter') submitNewSideThread();
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          e.stopPropagation();
                          creatingNew = false;
                        }
                      }}
                    />
                    <input
                      class="sp-input selectable"
                      placeholder="Goal or topic (optional)"
                      bind:value={newSideTopic}
                      onkeydown={(e) => {
                        if (e.key === 'Enter') submitNewSideThread();
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          e.stopPropagation();
                          creatingNew = false;
                        }
                      }}
                    />
                    <div class="sp-form-actions">
                      <button class="btn-ghost" onclick={() => (creatingNew = false)}>Cancel</button>
                      <button
                        class="btn-primary"
                        disabled={!newSideTitle.trim() || creatingSideBusy}
                        onclick={submitNewSideThread}
                      >
                        {creatingSideBusy ? 'Creating…' : 'Create'}
                      </button>
                    </div>
                  </div>
                {/if}

                <div class="sp-list">
                  {#each store.sideThreads as st (st.id)}
                    <button
                      class="sp-row"
                      class:active={st.id === sideThread.id}
                      onclick={() => {
                        switcherOpen = false;
                        if (st.id !== sideThread.id) store.openSideThread(st.id);
                      }}
                    >
                      <div class="sp-row-main">
                        <span class="sp-row-title">{st.title}</span>
                        {#if st.last_message_preview}
                          <span class="sp-row-preview">{st.last_message_preview}</span>
                        {/if}
                      </div>
                      {#if (st.message_count ?? 0) > 0}
                        <span class="sp-row-count">{st.message_count}</span>
                      {/if}
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
          </div>
        </div>

        <div class="side-header-actions">
          <button
            class="decision-btn"
            class:active={decisionOpen}
            onclick={(e) => {
              e.stopPropagation();
              switcherOpen = false;
              decisionOpen = !decisionOpen;
            }}
            title="Post a decision summary back to the main thread"
          >
            <CheckCircle2 size={13} />
            <span>Post decision</span>
          </button>

          <button
            class="side-close-btn"
            onclick={() => store.closeSideThread()}
            title="Close side thread"
            aria-label="Close side thread"
          >
            <X size={16} />
          </button>
        </div>
      </div>

      <div class="side-title-row">
        {#if editingTitle}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="side-title-input selectable"
            autofocus
            bind:value={titleDraft}
            onblur={saveTitle}
            onkeydown={(e) => {
              if (e.key === 'Enter') saveTitle();
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                titleDraft = sideThread.title;
                editingTitle = false;
              }
            }}
          />
        {:else}
          <button
            class="side-title-btn"
            onclick={() => {
              titleDraft = sideThread.title;
              editingTitle = true;
            }}
            title="Click to rename side thread"
          >
            <span class="side-title-text">{sideThread.title}</span>
            <Pencil size={12} class="edit-ico" />
          </button>
        {/if}
      </div>

      {#if sideThread.topic && !anchoredMessage}
        <p class="side-topic">{sideThread.topic}</p>
      {/if}
    </header>

    <!-- Post Decision Inline Drawer -->
    {#if decisionOpen}
      <div class="decision-drawer">
        <div class="decision-head">
          <span>Post decision to #{parentThread?.slug ?? 'main thread'}</span>
          <button
            class="decision-x"
            onclick={() => (decisionOpen = false)}
            aria-label="Cancel decision"
          >
            <X size={14} />
          </button>
        </div>
        <!-- svelte-ignore a11y_autofocus -->
        <textarea
          class="decision-textarea selectable"
          rows="3"
          autofocus
          bind:value={decisionDraft}
          placeholder="Summarize the decision or takeaway (leave blank to use the latest reply)..."
          onkeydown={(e) => {
            if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              submitDecision();
            }
            if (e.key === 'Escape') decisionOpen = false;
          }}
        ></textarea>
        <div class="decision-actions">
          <button class="btn-ghost" onclick={() => (decisionOpen = false)}>Cancel</button>
          <button
            class="btn-primary"
            disabled={store.postingDecision}
            onclick={submitDecision}
          >
            <Send size={12} />
            <span>{store.postingDecision ? 'Posting…' : 'Post to main thread'}</span>
          </button>
        </div>
      </div>
    {/if}

    <!-- Pinned Decisions Breakdown for this Side Thread -->
    <div class="side-decisions-wrap">
      <DecisionsPanel
        decisions={sideDecisions}
        mode="side"
        activeDecisionId={store.activeDecisionId}
        onSelectDecision={(d) => store.openDecisionSubChat(d.id)}
        onCreateDecision={async (title, summary) => {
          await store.createDecision(
            title,
            summary,
            sideThread.id,
            sideThread.parent_message_id ?? null
          );
        }}
        onToggleResolve={(d) => {
          if (d.status === 'resolved') {
            store.reopenDecision(d.id);
          } else {
            store.resolveDecision(d.id, d.resolution || 'Resolved');
          }
        }}
      />
    </div>

    <!-- Anchored Message Full-Content Card -->
    {#if anchoredMessage}
      {@const anchorBadge =
        anchoredMessage.sender_type === 'bot'
          ? getBotModelBadge(anchoredMessage.sender_bot_id, anchoredMessage.sender_provider)
          : null}
      <div class="anchor-card" class:collapsed={anchorCollapsed}>
        <button
          class="anchor-header"
          onclick={() => (anchorCollapsed = !anchorCollapsed)}
          aria-expanded={!anchorCollapsed}
        >
          <div class="anchor-author">
            {#if anchoredMessage.sender_type === 'user'}
              <div class="anchor-user-av">{store.settings.user_initials}</div>
            {:else}
              <BotAvatar
                shape={anchoredMessage.sender_shape || 'hexagon'}
                color={anchoredMessage.sender_color || '#4d9bff'}
                size={20}
              />
            {/if}
            <span class="anchor-label">Anchored Message</span>
            <span class="anchor-sep">·</span>
            <span class="anchor-name">{anchoredMessage.sender_name}</span>
            {#if anchorBadge}
              <span class="engine-badge" data-kind={anchorBadge.kind}>{anchorBadge.label}</span>
            {/if}
            <span class="anchor-time">{formatClockTime(anchoredMessage.created_at)}</span>
          </div>
          <span class="anchor-chevron">
            {#if anchorCollapsed}
              <ChevronDown size={14} />
            {:else}
              <ChevronUp size={14} />
            {/if}
          </span>
        </button>

        {#if !anchorCollapsed}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="anchor-body md-content selectable" onclick={handleMarkdownClick}>
            {@html renderThreadMarkdown(anchoredMessage.content, knownBotNames)}
          </div>
        {/if}
      </div>
    {/if}
    {/if}

    <!-- Side Thread / Decision Sub-Chat Message Stream -->
    <div
      class="side-scroll"
      class:is-scrolling={isScrolling}
      bind:this={scrollEl}
      onscroll={handleScroll}
    >
      <div class="side-stream">
        {#if activeMessages.length === 0 && !isStreaming}
          <div class="empty-side">
            <div class="empty-ico"><MessageSquare size={20} /></div>
            <p>
              {#if isDecisionMode}
                Discuss options and align on this decision with your bots, then mark it resolved above.
              {:else if anchoredMessage}
                Discuss, refine, or ask bots about this message without cluttering the main thread.
              {:else}
                Start a focused discussion here, then post your decision back to the main thread.
              {/if}
            </p>
          </div>
        {/if}

        {#each activeMessages as msg, idx (msg.id)}
          {#if shouldShowDaySep(idx)}
            <div class="day-divider">
              <span>{formatMessageTimestamp(msg.created_at)}</span>
            </div>
          {/if}

          {#if msg.sender_type === 'system' && msg.metadata?.kind === 'handoff_pickup'}
            <div class="system-card-row" data-msg-id={msg.id}>
              <HandoffCard
                metadata={msg.metadata}
                fallbackText={msg.content}
                onJumpToSource={jumpToPaneMessage}
              />
            </div>
          {:else if msg.metadata?.kind === 'summary' || (msg.sender_type === 'system' && msg.sender_name === 'Summary')}
            <div class="system-card-row" data-msg-id={msg.id}>
              <ThreadSummaryCard
                content={msg.content}
                timestamp={formatClockTime(msg.created_at)}
                onCopy={() => store.copyText(stripAcpActivityMarkers(msg.content), 'Summary copied')}
              />
            </div>
          {:else if msg.sender_type === 'system'}
            <div class="system-row" data-msg-id={msg.id}>
              <span class="system-pill">{msg.content}</span>
            </div>
          {:else}
            {@const compact = isCompactWithPrev(idx)}
            {@const isUser = msg.sender_type === 'user'}
            {@const replySource = findReplySource(msg.reply_to_id)}
            {@const badge =
              msg.sender_type === 'bot'
                ? getBotModelBadge(msg.sender_bot_id, msg.sender_provider)
                : null}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="msg-row"
              class:is-user={isUser}
              class:compact
              data-msg-id={msg.id}
              oncontextmenu={(e) => {
                e.preventDefault();
                openMsgMenu(e.clientX, e.clientY, msg);
              }}
            >
              <div class="msg-col" class:is-user={isUser}>
                {#if !isUser && !compact}
                  <div class="speaker-line">
                    <BotAvatar
                      shape={msg.sender_shape || 'hexagon'}
                      color={msg.sender_color || '#4d9bff'}
                      size={18}
                      expression={msg.sender_bot_id && store.happyBotId === msg.sender_bot_id ? 'happy' : 'neutral'}
                    />
                    <span class="speaker-name">{msg.sender_name}</span>
                    {#if badge}
                      <span class="engine-badge" data-kind={badge.kind}>
                        {badge.label}
                      </span>
                    {/if}
                    <span class="msg-time">{formatClockTime(msg.created_at)}</span>
                  </div>
                {/if}

                {#if replySource}
                  <div class="reply-quote">
                    <span class="rq-bar"></span>
                    <span class="rq-author">{replySource.sender_name}:</span>
                    <span class="rq-snippet">{replySource.content || 'Attachment'}</span>
                  </div>
                {/if}

                {#if editingMsgId === msg.id}
                  <div class="inline-edit-box">
                    <!-- svelte-ignore a11y_autofocus -->
                    <textarea
                      class="inline-edit-textarea selectable"
                      rows="3"
                      autofocus
                      bind:value={editingMsgDraft}
                      onkeydown={(e) => {
                        if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
                          e.preventDefault();
                          saveEditMsg(msg);
                        }
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          e.stopPropagation();
                          editingMsgId = null;
                        }
                      }}
                    ></textarea>
                    <div class="inline-edit-actions">
                      <button class="btn-ghost" onclick={() => (editingMsgId = null)}>Cancel</button>
                      <button class="btn-primary" onclick={() => saveEditMsg(msg)}>Save</button>
                    </div>
                  </div>
                {:else if msg.metadata?.kind === 'handoff_pickup'}
                  <div class="bubble-line" class:is-user={isUser}>
                    <div class="card-msg-wrap">
                      <HandoffCard
                        metadata={msg.metadata}
                        fallbackText={msg.content}
                      />
                    </div>
                  </div>
                {:else if msg.metadata?.kind === 'status_update'}
                  <div class="bubble-line" class:is-user={isUser}>
                    <div class="card-msg-wrap">
                      <StatusUpdateCard
                        senderName={msg.sender_name}
                        senderShape={msg.sender_shape}
                        senderColor={msg.sender_color}
                        timestamp={formatClockTime(msg.created_at)}
                        status={msg.metadata.status}
                        summary={msg.metadata.summary || msg.content}
                      />
                    </div>
                  </div>
                {:else if msg.metadata?.kind === 'decision_needed'}
                  <div class="bubble-line" class:is-user={isUser}>
                    <div class="card-msg-wrap">
                      <DecisionNeededCard
                        metadata={msg.metadata}
                        fallbackTitle={msg.content}
                        senderName={msg.sender_name}
                        senderShape={msg.sender_shape}
                        senderColor={msg.sender_color}
                        timestamp={formatClockTime(msg.created_at)}
                        liveDecision={store.threadDecisions.find(
                          (d) => d.id === msg.metadata?.decision_id
                        ) ?? null}
                        onDiscuss={(id) => store.openDecisionSubChat(id)}
                        onResolve={(id, res) => store.resolveDecision(id, res)}
                      />
                    </div>
                  </div>
                {:else if msg.content}
                  <div class="bubble-line" class:is-user={isUser}>
                    <!-- svelte-ignore a11y_click_events_have_key_events -->
                    <!-- svelte-ignore a11y_no_static_element_interactions -->
                    <div
                      class="bubble selectable"
                      class:user-bubble={isUser}
                      class:bot-bubble={!isUser}
                      onclick={handleMarkdownClick}
                    >
                      <div class="md-content">
                        {@html renderThreadMarkdown(msg.content, knownBotNames)}
                      </div>
                    </div>
                    <div class="hover-actions">
                      <button
                        class="tb-btn"
                        title="React"
                        onclick={(e) => {
                          e.stopPropagation();
                          const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                          openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                        }}
                      >
                        <Smile size={13} />
                      </button>
                      <button
                        class="tb-btn"
                        title="Reply"
                        onclick={() => {
                          if (isDecisionMode) store.decisionReplyTo = msg;
                          else store.sideThreadReplyTo = msg;
                        }}
                      >
                        <Reply size={13} />
                      </button>
                      {#if msg.sender_type === 'bot'}
                        <button
                          class="tb-btn"
                          title="Regenerate"
                          disabled={isStreaming}
                          onclick={() =>
                            isDecisionMode
                              ? store.regenerateDecisionMessage(msg.id)
                              : store.regenerateSideThreadMessage(msg.id)
                          }
                        >
                          <RefreshCw size={13} />
                        </button>
                      {/if}
                      <button class="tb-btn" title="Edit" onclick={() => startEditMsg(msg)}>
                        <Pencil size={13} />
                      </button>
                      <button
                        class="tb-btn"
                        title="Copy"
                        onclick={() => store.copyText(msg.content, 'Message copied')}
                      >
                        <Copy size={13} />
                      </button>
                      <button
                        class="tb-btn"
                        title="More"
                        onclick={(e) => {
                          e.stopPropagation();
                          const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                          openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                        }}
                      >
                        <MoreHorizontal size={13} />
                      </button>
                    </div>
                  </div>
                {/if}

                {#if msg.attachments.length > 0}
                  <div class="attachments-wrap" class:is-user={isUser}>
                    {#each msg.attachments as att (att.id)}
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
                          <FileText size={14} />
                          <span>{att.original_name}</span>
                        </button>
                      {/if}
                    {/each}
                  </div>
                {/if}

                {#if (msg.artifacts?.length ?? 0) > 0}
                  <div class="artifacts-wrap" class:is-user={isUser}>
                    {#each msg.artifacts ?? [] as art (art.id)}
                      <ArtifactCard artifact={art} />
                    {/each}
                  </div>
                {/if}

                {#if msg.reactions.length > 0}
                  <div class="reactions-bar" class:is-user={isUser}>
                    {#each msg.reactions as r (r.emoji)}
                      <button
                        class="reaction-pill"
                        onclick={() =>
                          isDecisionMode
                            ? store.toggleDecisionReaction(msg.id, r.emoji)
                            : store.toggleSideThreadReaction(msg.id, r.emoji)
                        }
                      >
                        <span>{r.emoji}</span>
                        {#if r.count > 1}
                          <span class="r-count">{r.count}</span>
                        {/if}
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            </div>
          {/if}
        {/each}

        <!-- Live per-bot typing / streaming indicator -->
        {#if activeThinkingBot}
          {@const tb = activeThinkingBot}
          {@const tbBadge = getBotModelBadge(tb.bot_id, tb.bot_provider)}
          <div class="msg-row streaming-row">
            <div class="msg-col">
              <div class="speaker-line">
                <BotAvatar shape={tb.bot_shape} color={tb.bot_color} size={18} animate="think" />
                <span class="speaker-name">{tb.bot_name}</span>
                {#if tbBadge}
                  <span class="engine-badge" data-kind={tbBadge.kind}>{tbBadge.label}</span>
                {/if}
                <TypingDots size={4} color="#f59e0b" />
                <button
                  class="stop-stream-pill"
                  onclick={() => store.stopStreaming(activePaneThread.id)}
                  title="Stop generating"
                >
                  <Square size={9} fill="currentColor" />
                  <span>Stop</span>
                </button>
              </div>
              {#if cleanActiveStreamingText}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="bubble bot-bubble selectable" onclick={handleMarkdownClick}>
                  <div class="md-content">
                    {@html renderThreadMarkdown(cleanActiveStreamingText, knownBotNames)}
                  </div>
                </div>
              {/if}
            </div>
          </div>
        {:else if isStreaming}
          <div class="streaming-fallback-bar">
            <TypingDots size={4.5} color="#f59e0b" />
            <span class="typing-label">Working</span>
            <button
              class="stop-stream-pill"
              onclick={() => store.stopStreaming(activePaneThread.id)}
              title="Stop generating"
            >
              <Square size={9} fill="currentColor" />
              <span>Stop</span>
            </button>
          </div>
        {/if}
      </div>
    </div>

    {#if !isNearBottom && activeMessages.length > 0}
      <button
        class="scroll-bottom-btn"
        onclick={() => scrollToBottom(true)}
        title="Scroll to bottom"
        aria-label="Scroll to bottom"
      >
        <ArrowDown size={14} />
        <span>Bottom</span>
      </button>
    {/if}

    <ThreadComposer thread={activePaneThread} mode={isDecisionMode ? 'decision' : 'side'} />
  </aside>
{/if}

{#if msgMenu}
  {@const m = msgMenu.msg}
  <div
    class="msg-context"
    role="menu"
    tabindex="-1"
    style:left="{msgMenu.x}px"
    style:top="{msgMenu.y}px"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === 'Escape' && (msgMenu = null)}
  >
    <div class="emoji-row">
      {#each quickEmojis as em (em)}
        <button
          class="emoji-btn"
          onclick={() => {
            const target = m;
            msgMenu = null;
            if (isDecisionMode) store.toggleDecisionReaction(target.id, em);
            else store.toggleSideThreadReaction(target.id, em);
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
        const target = m;
        msgMenu = null;
        if (isDecisionMode) store.decisionReplyTo = target;
        else store.sideThreadReplyTo = target;
      }}
    >
      <Reply size={14} />
      <span>Reply</span>
    </button>
    {#if m.sender_type === 'bot'}
      <button
        class="ctx-item"
        disabled={isStreaming}
        onclick={() => {
          const target = m;
          msgMenu = null;
          if (isDecisionMode) store.regenerateDecisionMessage(target.id);
          else store.regenerateSideThreadMessage(target.id);
        }}
      >
        <RefreshCw size={14} />
        <span>Regenerate</span>
      </button>
    {/if}
    <button class="ctx-item" onclick={() => startEditMsg(m)}>
      <Pencil size={14} />
      <span>Edit</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.copyText(target.content, 'Message copied');
      }}
    >
      <Copy size={14} />
      <span>Copy text</span>
    </button>
    <div class="ctx-div"></div>
    <button
      class="ctx-item danger"
      onclick={() => {
        const target = m;
        msgMenu = null;
        if (isDecisionMode) store.deleteDecisionMessage(target.id);
        else store.deleteSideThreadMessage(target.id);
      }}
    >
      <Trash2 size={14} />
      <span>Delete</span>
    </button>
  </div>
{/if}

<style>
  .side-pane {
    width: clamp(360px, 42%, 520px);
    flex-shrink: 0;
    border-left: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg-chat);
    position: relative;
    min-width: 0;
    overflow-x: hidden;
  }

  .drop-overlay {
    position: absolute;
    inset: 10px;
    border-radius: 14px;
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
    gap: 6px;
    color: #ffffff;
    font-size: 13.5px;
    font-weight: 600;
  }

  .side-header {
    padding: 12px 14px 10px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex-shrink: 0;
  }

  .side-header-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .side-badge-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .side-badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 8px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.01em;
    flex-shrink: 0;
  }

  .switcher-anchor {
    position: relative;
  }

  .switcher-btn {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    height: 22px;
    padding: 0 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-secondary);
    font-size: 11px;
    font-weight: 600;
  }

  .switcher-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .side-popover {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    width: 280px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 16px;
    padding: 8px;
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.35);
    z-index: 80;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .sp-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 2px 4px 4px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .sp-new-toggle {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 3px 8px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
  }

  .sp-new-toggle:hover {
    filter: brightness(1.08);
  }

  .sp-create-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-radius: 9px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
  }

  .sp-input {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 7px;
    padding: 6px 8px;
    font-size: 12.5px;
    color: var(--text-strong);
    outline: none;
  }

  .sp-input:focus {
    border-color: var(--accent-color);
  }

  .sp-form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .sp-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 240px;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .sp-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 7px 8px;
    border-radius: 8px;
    text-align: left;
    color: var(--text-primary);
  }

  .sp-row:hover {
    background: var(--bg-surface-hover);
  }

  .sp-row.active {
    background: var(--accent-soft);
    color: var(--text-strong);
  }

  .sp-row-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .sp-row-title {
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sp-row-preview {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sp-row-count {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-surface-hover);
    padding: 1px 6px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .side-header-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .decision-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 32px;
    padding: 0 12px;
    border-radius: 999px;
    background: rgba(16, 185, 129, 0.14);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(16, 185, 129, 0.32);
    color: #34d399;
    font-size: 12px;
    font-weight: 600;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  :global(:root[data-theme="light"]) .decision-btn {
    color: #047857;
    background: rgba(16, 185, 129, 0.12);
    border-color: rgba(16, 185, 129, 0.35);
  }

  .decision-btn:hover,
  .decision-btn.active {
    background: rgba(16, 185, 129, 0.22);
    border-color: rgba(16, 185, 129, 0.48);
  }

  .side-close-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
    transition: background 0.12s ease, color 0.12s ease;
  }

  .side-close-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .side-close-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .side-title-row {
    display: flex;
    align-items: center;
    min-width: 0;
  }

  .side-title-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 2px 4px;
    margin-left: -4px;
    border-radius: 6px;
    text-align: left;
    color: var(--text-strong);
  }

  .side-title-btn:hover {
    background: var(--bg-surface);
  }

  .side-title-btn :global(.edit-ico) {
    opacity: 0;
    color: var(--text-muted);
    flex-shrink: 0;
    transition: opacity 0.12s ease;
  }

  .side-title-btn:hover :global(.edit-ico) {
    opacity: 1;
  }

  .side-title-text {
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .side-title-input {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--accent-color);
    border-radius: 7px;
    padding: 4px 8px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    outline: none;
  }

  .side-topic {
    margin: 0;
    font-size: 12px;
    color: var(--text-secondary);
    line-height: 1.4;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  /* Post Decision Drawer */
  .decision-drawer {
    padding: 10px 14px;
    background: rgba(16, 185, 129, 0.08);
    border-bottom: 1px solid rgba(16, 185, 129, 0.25);
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex-shrink: 0;
  }

  .decision-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 600;
    color: #34d399;
  }

  :global(:root[data-theme="light"]) .decision-head {
    color: #047857;
  }

  .decision-x {
    color: var(--text-secondary);
    padding: 2px;
    border-radius: 5px;
  }

  .decision-x:hover {
    color: var(--text-strong);
    background: var(--bg-surface-hover);
  }

  .decision-textarea {
    width: 100%;
    background: var(--bg-chat);
    border: 1px solid var(--border-medium);
    border-radius: 9px;
    padding: 8px 10px;
    font-size: 13px;
    line-height: 1.45;
    color: var(--text-strong);
    resize: vertical;
    outline: none;
  }

  .decision-textarea:focus {
    border-color: rgba(16, 185, 129, 0.6);
  }

  .decision-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  /* Anchored Message Card */
  .anchor-card {
    margin: 10px 14px 4px;
    border-radius: 16px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    max-height: 38%;
    flex-shrink: 0;
    overflow: hidden;
  }

  .anchor-card.collapsed {
    max-height: none;
  }

  .anchor-header {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 11px;
    background: transparent;
    border-bottom: 1px solid var(--border-subtle);
    text-align: left;
    flex-shrink: 0;
  }

  .anchor-card.collapsed .anchor-header {
    border-bottom: none;
  }

  .anchor-header:hover {
    background: var(--bg-surface-hover);
  }

  .anchor-author {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1;
    overflow: hidden;
  }

  .anchor-user-av {
    width: 20px;
    height: 20px;
    border-radius: 6px;
    background: var(--bg-surface-active);
    color: var(--text-strong);
    font-size: 10px;
    font-weight: 600;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .anchor-label {
    font-size: 11px;
    font-weight: 600;
    color: var(--accent-color);
    text-transform: uppercase;
    letter-spacing: 0.03em;
    flex-shrink: 0;
  }

  .anchor-sep {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .anchor-name {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .anchor-time {
    font-size: 11px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .anchor-chevron {
    color: var(--text-secondary);
    display: flex;
    flex-shrink: 0;
  }

  .anchor-body {
    padding: 10px 12px;
    overflow-y: auto;
    overflow-x: hidden;
    min-height: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-primary);
  }

  /* Message Stream */
  .side-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    padding: 10px 14px 12px;
    scrollbar-width: thin;
    scrollbar-color: transparent transparent;
  }

  .side-scroll.is-scrolling {
    scrollbar-color: rgba(255, 255, 255, 0.22) transparent;
  }

  .side-scroll::-webkit-scrollbar {
    width: 6px;
    height: 0;
  }

  .side-scroll::-webkit-scrollbar-track {
    background: transparent;
  }

  .side-scroll::-webkit-scrollbar-thumb {
    background: transparent;
    border-radius: 999px;
  }

  .side-scroll.is-scrolling::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.22);
  }

  .side-scroll.is-scrolling::-webkit-scrollbar-thumb:hover {
    background: rgba(255, 255, 255, 0.34);
  }

  :global(:root[data-theme="light"]) .side-scroll.is-scrolling {
    scrollbar-color: rgba(0, 0, 0, 0.24) transparent;
  }

  :global(:root[data-theme="light"]) .side-scroll.is-scrolling::-webkit-scrollbar-thumb {
    background: rgba(0, 0, 0, 0.24);
  }

  :global(:root[data-theme="light"]) .side-scroll.is-scrolling::-webkit-scrollbar-thumb:hover {
    background: rgba(0, 0, 0, 0.36);
  }

  .side-stream {
    display: flex;
    flex-direction: column;
    min-width: 0;
    max-width: 100%;
  }

  .empty-side {
    padding: 28px 20px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    color: var(--text-muted);
  }

  .empty-ico {
    width: 38px;
    height: 38px;
    border-radius: 11px;
    background: var(--bg-surface);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .empty-side p {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    max-width: 280px;
  }

  .day-divider {
    text-align: center;
    margin: 12px 0 10px;
  }

  .day-divider span {
    font-size: 11px;
    color: var(--text-secondary);
    font-weight: 400;
  }

  .system-row {
    display: flex;
    justify-content: center;
    padding: 4px 0;
  }

  .system-pill {
    font-size: 11.5px;
    color: var(--text-muted);
    background: var(--bg-surface);
    padding: 3px 10px;
    border-radius: 999px;
  }

  .msg-row {
    display: flex;
    justify-content: flex-start;
    margin-bottom: 9px;
    min-width: 0;
    max-width: 100%;
  }

  .msg-row.compact {
    margin-top: -3px;
  }

  .msg-row.is-user {
    justify-content: flex-end;
  }

  .msg-col {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    max-width: 92%;
    min-width: 0;
  }

  .msg-col.is-user {
    align-items: flex-end;
  }

  .speaker-line {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    margin: 0 0 4px 3px;
    min-width: 0;
  }

  .speaker-name {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
  }

  .engine-badge {
    font-size: 10px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface);
    color: var(--text-secondary);
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .msg-time {
    font-size: 10.5px;
    color: var(--text-muted);
    white-space: nowrap;
  }

  .bubble-line {
    position: relative;
    display: flex;
    align-items: center;
    min-width: 0;
    max-width: 100%;
  }

  .bubble-line.is-user {
    flex-direction: row-reverse;
  }

  .bubble {
    padding: 10px 14px;
    border-radius: 18px;
    font-size: 13.5px;
    line-height: 1.48;
    overflow-wrap: anywhere;
    word-break: normal;
    min-width: 0;
    max-width: 100%;
  }

  .bot-bubble {
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
  }

  .user-bubble {
    background: var(--user-bubble-bg);
    border: 1px solid var(--user-bubble-border);
    color: var(--text-primary);
    border-radius: 18px;
    padding: 8px 13px;
  }

  .user-bubble :global(.md-content) {
    color: var(--text-primary);
  }

  .user-bubble :global(.md-content a) {
    color: var(--accent-color);
    text-decoration: underline;
  }

  .user-bubble :global(.md-content code) {
    background: var(--bg-surface);
    color: var(--text-primary);
  }

  .user-bubble :global(.md-content .mention-pill) {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .reply-quote {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 2px 0 4px;
    font-size: 12px;
    color: var(--text-secondary);
    max-width: 100%;
  }

  .rq-bar {
    width: 2px;
    height: 14px;
    border-radius: 2px;
    background: var(--accent-color);
    flex-shrink: 0;
  }

  .rq-author {
    font-weight: 600;
    flex-shrink: 0;
  }

  .rq-snippet {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .inline-edit-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 4px;
    width: min(340px, 100%);
  }

  .inline-edit-textarea {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--accent-color);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13px;
    color: var(--text-strong);
    resize: vertical;
    outline: none;
  }

  .inline-edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .attachments-wrap {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
  }

  .attachments-wrap.is-user {
    justify-content: flex-end;
  }

  .img-card {
    border-radius: 12px;
    overflow: hidden;
    border: 1px solid var(--border-medium);
    max-width: 220px;
  }

  .img-card img {
    display: block;
    max-width: 100%;
    max-height: 180px;
    object-fit: cover;
  }

  .file-card {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-radius: 10px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    font-size: 12px;
    color: var(--text-primary);
    text-decoration: none;
  }

  .reactions-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 5px;
  }

  .reactions-bar.is-user {
    justify-content: flex-end;
  }

  .reaction-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    font-size: 12px;
    color: var(--text-primary);
  }

  .r-count {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .hover-actions {
    position: absolute;
    top: -14px;
    right: 8px;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px 5px;
    border-radius: 999px;
    background: rgba(29, 29, 31, 0.95);
    backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.12s ease;
    z-index: 12;
  }

  .bubble-line.is-user .hover-actions {
    right: auto;
    left: 8px;
  }

  :global(:root[data-theme='light']) .hover-actions {
    background: rgba(255, 255, 255, 0.96);
    border-color: rgba(15, 23, 42, 0.12);
    box-shadow: 0 6px 18px rgba(15, 23, 42, 0.12);
  }

  .msg-row:hover .hover-actions,
  .bubble-line:focus-within .hover-actions {
    opacity: 1;
    pointer-events: auto;
  }

  .tb-btn {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-secondary);
  }

  .tb-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .typing-label {
    font-size: 11.5px;
    color: var(--text-muted);
    font-style: italic;
  }

  .stop-stream-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(239, 68, 68, 0.16);
    color: #ef4444;
    font-size: 11px;
    font-weight: 600;
  }

  .streaming-fallback-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 14px;
  }

  .scroll-bottom-btn {
    position: absolute;
    bottom: 92px;
    right: 16px;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    font-size: 11.5px;
    font-weight: 500;
    box-shadow: 0 8px 20px rgba(0, 0, 0, 0.25);
    z-index: 15;
  }

  .btn-ghost {
    padding: 5px 10px;
    border-radius: 7px;
    font-size: 12px;
    color: var(--text-secondary);
    background: var(--bg-surface);
  }

  .btn-ghost:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .btn-primary {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 5px 11px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
    background: #3b82f6;
    color: #fff;
  }

  .btn-primary:hover:not(:disabled) {
    background: #2563eb;
  }

  .btn-primary:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .msg-context {
    position: fixed;
    width: 210px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 12px;
    padding: 6px;
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.35);
    z-index: 120;
  }

  .emoji-row {
    display: flex;
    justify-content: space-between;
    padding: 2px 4px 4px;
  }

  .emoji-btn {
    width: 32px;
    height: 30px;
    border-radius: 7px;
    font-size: 15px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .emoji-btn:hover {
    background: var(--bg-surface-hover);
  }

  .ctx-div {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px 0;
  }

  .ctx-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px;
    border-radius: 8px;
    font-size: 13px;
    color: var(--text-primary);
    text-align: left;
  }

  .ctx-item:hover:not(:disabled) {
    background: var(--bg-surface-hover);
  }

  .ctx-item.danger {
    color: #ef4444;
  }

  .ctx-item.danger:hover {
    background: rgba(239, 68, 68, 0.12);
  }

  /* Side Decisions Panel Wrapper */
  .side-decisions-wrap {
    padding: 6px 14px 4px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    flex-shrink: 0;
  }

  .card-msg-wrap {
    margin-top: 4px;
  }

  .system-card-row {
    padding: 5px 0;
  }

  /* Decision Sub-Chat Header & Resolution Controls */
  .decision-header {
    gap: 8px;
  }

  .decision-breadcrumb-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .back-breadcrumb-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    margin-left: -4px;
    border-radius: 7px;
    font-size: 12px;
    font-weight: 600;
    color: var(--accent-color);
    background: transparent;
    transition: background-color 0.12s ease;
  }

  .back-breadcrumb-btn:hover {
    background: var(--accent-soft);
  }

  .back-breadcrumb-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .decision-title-row {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .decision-status-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .decision-open-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #d99b26;
    display: inline-block;
  }

  .decision-heading {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.35;
    flex: 1;
    min-width: 0;
  }

  .decision-state-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .decision-summary-line {
    margin: 0;
    max-height: 140px;
    overflow-y: auto;
    font-size: 12px;
    line-height: 1.42;
    color: var(--text-secondary);
  }

  .decision-summary-line :global(p:first-child) {
    margin-top: 0;
  }

  .decision-summary-line :global(p:last-child) {
    margin-bottom: 0;
  }

  .resolution-banner {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 0 2px;
    border-top: 1px solid var(--border-subtle);
    background: transparent;
  }

  .resolution-banner-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }

  .resolution-banner-head {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
  }

  .resolution-banner-text {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.42;
    color: var(--text-primary);
  }

  .reopen-decision-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 7px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    flex-shrink: 0;
    cursor: pointer;
  }

  .reopen-decision-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .reopen-decision-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .resolve-bar {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .resolve-input {
    flex: 1;
    min-width: 0;
    padding: 6px 9px;
    border-radius: 8px;
    border: 1px solid var(--border-medium);
    background: var(--bg-composer);
    color: var(--text-primary);
    font-size: 12px;
    outline: none;
  }

  .resolve-input:focus {
    border-color: var(--border-medium);
  }

  .resolve-input:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .resolve-input::placeholder {
    color: var(--text-muted);
  }

  .mark-resolved-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 6px 12px;
    border-radius: 999px;
    border: none;
    background: var(--text-strong);
    color: var(--bg-chat);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
    transition: opacity 0.14s ease;
  }

  .mark-resolved-btn:hover:not(:disabled) {
    opacity: 0.88;
  }

  .mark-resolved-btn:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 2px;
  }

  .mark-resolved-btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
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
</style>
