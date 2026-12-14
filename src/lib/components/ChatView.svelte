<script lang="ts">
  import {
    Folder,
    Upload,
    Camera,
    ExternalLink,
    ArrowDown,
    Pin,
    Archive,
    ArchiveRestore,
    ArrowRightLeft,
    Loader2,
    GitBranch
  } from 'lucide-svelte';
  import ApprovalCard from './ApprovalCard.svelte';
  import ChatComposer from './ChatComposer.svelte';
  import ContextDrawer from './ContextDrawer.svelte';
  import MessageItem from './MessageItem.svelte';
  import PermissionCard from './PermissionCard.svelte';
  import ResizeHandle from './ResizeHandle.svelte';
  import StreamingStatusRow from './StreamingStatusRow.svelte';
  import TaskPlanCard from './TaskPlanCard.svelte';
  import { resolveAttachmentUrl } from '../api';
  import {
    handleMarkdownClickEvent,
    renderMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
  import {
    DRAWER_DEFAULT_WIDTH,
    DRAWER_MAX_WIDTH,
    DRAWER_MIN_WIDTH,
    MIN_MAIN_WIDTH
  } from '../panelResize';
  import { store } from '../stores/app.svelte';
  import type { BrowserScreenshot } from '../types';

  let workspaceEl = $state<HTMLElement | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let composerRef = $state<ReturnType<typeof ChatComposer> | undefined>();
  let dragOver = $state(false);
  let isNearBottom = $state(true);

  const chat = $derived(store.activeChat);
  const activeProject = $derived(store.activeProject);
  const isStreaming = $derived(store.isActiveChatStreaming);
  const streamHtml = $derived(
    store.streamingContent ? renderMarkdown(stripAcpActivityMarkers(store.streamingContent)) : ''
  );
  const lastAssistantId = $derived.by(() => {
    for (let i = store.messages.length - 1; i >= 0; i--) {
      if (store.messages[i].role === 'assistant') return store.messages[i].id;
    }
    return null;
  });

  const activePlan = $derived.by(() => {
    if (isStreaming) return store.streamingPlan;
    const lastMsg = store.messages[store.messages.length - 1];
    if (lastMsg && lastMsg.role === 'assistant' && lastMsg.plan && lastMsg.plan.length > 0) {
      return lastMsg.plan;
    }
    return [];
  });

  const trayApprovals = $derived(
    chat ? store.otherPendingApprovals : store.pendingApprovals.filter((a) => a.status === 'pending')
  );

  $effect(() => {
    // Auto-scroll when messages, streaming content, thoughts, tools, or cards grow
    void store.messages.length;
    void store.streamingContent;
    void store.streamingPlan;
    void store.streamingStatusLabel;
    void store.streamingToolCalls.length;
    void store.activeChatPermissions.length;
    void store.activeChatApprovals.length;
    if (isNearBottom && scrollEl) {
      requestAnimationFrame(() => {
        if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
      });
    }
  });

  function handleScroll() {
    if (!scrollEl) return;
    const dist = scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight;
    isNearBottom = dist < 120;
  }

  function scrollToBottom(smooth = true) {
    if (!scrollEl) return;
    scrollEl.scrollTo({
      top: scrollEl.scrollHeight,
      behavior: smooth ? 'smooth' : 'auto'
    });
    isNearBottom = true;
  }

  function handleStreamingMarkdownClick(e: MouseEvent) {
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
  <div class="chat-column">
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
      <header class="chat-header" aria-label="Active chat header">
        <div class="chat-header-main">
          <h1 class="chat-header-title" title={chat.title}>{chat.title}</h1>
          {#if chat.archived}
            <span class="chat-header-badge archived">Archived</span>
          {/if}
          {#if activeProject}
            <span class="chat-header-meta" title={activeProject.path || activeProject.name}>
              <span class="chat-header-dot" style:background={activeProject.color} aria-hidden="true"></span>
              <span>{activeProject.name}</span>
              {#if chat.branch}
                <GitBranch size={11} aria-hidden="true" />
                <span class="chat-header-branch">{chat.branch}</span>
              {/if}
            </span>
          {/if}
        </div>
        <div class="chat-header-actions">
          <button
            type="button"
            class="chat-hdr-btn"
            onclick={() => (store.handoffModalOpen = true)}
            title="Hand off thread to another agent"
            aria-label="Hand off thread to another agent"
          >
            <ArrowRightLeft size={14} aria-hidden="true" />
          </button>
          {#if !chat.archived}
            <button
              type="button"
              class="chat-hdr-btn"
              class:active={chat.pinned}
              aria-pressed={chat.pinned}
              onclick={() => void store.togglePinChat(chat.id)}
              title={chat.pinned ? 'Unpin chat' : 'Pin chat'}
              aria-label={chat.pinned ? 'Unpin chat' : 'Pin chat'}
            >
              <Pin size={14} aria-hidden="true" />
            </button>
          {/if}
          <button
            type="button"
            class="chat-hdr-btn"
            onclick={() =>
              void (chat.archived ? store.unarchiveChat(chat.id) : store.archiveChat(chat.id))}
            title={chat.archived ? 'Restore from archive' : 'Archive chat'}
            aria-label={chat.archived ? 'Restore chat from archive' : 'Archive chat'}
          >
            {#if chat.archived}
              <ArchiveRestore size={14} aria-hidden="true" />
            {:else}
              <Archive size={14} aria-hidden="true" />
            {/if}
          </button>
        </div>
      </header>

      <div
        bind:this={scrollEl}
        class="messages-scroll"
        onscroll={handleScroll}
      >
        <div class="messages-inner">
          {#each store.messages as msg (msg.id)}
            <MessageItem message={msg} isLastAssistant={msg.id === lastAssistantId} />
          {/each}

          {#if isStreaming}
            <article class="streaming-row" aria-label="Assistant responding" aria-busy="true">
              <StreamingStatusRow
                label={store.streamingStatusLabel}
                startedAt={store.streamingStartedAt ?? Date.now()}
                toolCalls={store.streamingToolCalls}
                thoughts={store.streamingThoughts}
              />

              {#if streamHtml}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="md-content streaming-content selectable"
                  onclick={handleStreamingMarkdownClick}
                >{@html streamHtml}</div>
              {/if}
            </article>
          {/if}

          {#if store.activeChatPermissions.length > 0}
            <div class="inline-cards" aria-label="Pending permission requests">
              {#each store.activeChatPermissions as perm (perm.id)}
                <PermissionCard permission={perm} />
              {/each}
            </div>
          {/if}

          {#if store.activeChatApprovals.length > 0}
            <div class="inline-cards" aria-label="Pending approval requests">
              {#each store.activeChatApprovals as appr (appr.id)}
                <ApprovalCard approval={appr} />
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
        </div>
      </div>

      <div class="composer-dock">
        {#if !isNearBottom}
          <button
            type="button"
            class="scroll-to-bottom-btn"
            onclick={() => scrollToBottom(true)}
            aria-label="Scroll to latest messages"
            title="Scroll to bottom"
          >
            <ArrowDown size={14} aria-hidden="true" />
            {#if isStreaming}
              <span>New messages</span>
            {/if}
          </button>
        {/if}
        <div class="composer-dock-inner">
          {#if activePlan.length > 0}
            <TaskPlanCard entries={activePlan} live={isStreaming} />
          {/if}
          <ChatComposer bind:this={composerRef} placeholder="Reply..." />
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
  }

  .approval-tray {
    padding: 8px 16px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-elevated);
    max-height: 260px;
    overflow-y: auto;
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
    height: 44px;
    flex-shrink: 0;
    padding: 0 14px 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    background: var(--bg-chat);
  }

  .chat-header-main {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    flex: 1;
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

  .chat-header-badge {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .chat-header-meta {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 240px;
    flex-shrink: 1;
  }

  .chat-header-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .chat-header-branch {
    font-family: var(--font-mono);
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .chat-header-actions {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .chat-hdr-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .chat-hdr-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .chat-hdr-btn.active {
    color: var(--accent-color);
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
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
  }

  .empty-inner {
    width: 100%;
    max-width: 680px;
    display: flex;
    flex-direction: column;
    gap: 16px;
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
    overflow-y: auto;
    padding: 18px 20px 24px;
  }

  .messages-inner {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }

  .streaming-row {
    padding: 12px 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .streaming-content {
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-primary);
  }

  .inline-cards {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 6px 0;
  }

  .screenshots-section {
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
    color: var(--accent-color);
    text-decoration: none;
    overflow: hidden;
  }

  .shot-url span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .composer-dock {
    position: relative;
    padding: 8px 20px 16px;
    flex-shrink: 0;
  }

  .scroll-to-bottom-btn {
    position: absolute;
    top: -38px;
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
    z-index: 20;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .scroll-to-bottom-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
    border-color: var(--accent-border);
  }

  .composer-dock-inner {
    max-width: 760px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
</style>
