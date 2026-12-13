<script lang="ts">
  import {
    MoreHorizontal,
    RotateCcw,
    Eraser,
    Trash2,
    Folder,
    Upload,
    ArrowRightLeft,
    PanelRight,
    Brain,
    Wrench,
    Camera,
    ExternalLink,
    GitBranch,
    GitFork
  } from 'lucide-svelte';
  import ApprovalCard from './ApprovalCard.svelte';
  import ChatComposer from './ChatComposer.svelte';
  import ContextDrawer from './ContextDrawer.svelte';
  import GitDiffView from './GitDiffView.svelte';
  import MessageItem from './MessageItem.svelte';
  import ModelPickerMenu from './ModelPickerMenu.svelte';
  import PermissionCard from './PermissionCard.svelte';
  import ResizeHandle from './ResizeHandle.svelte';
  import TaskPlanCard from './TaskPlanCard.svelte';
  import TypingDots from './TypingDots.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { isUnifiedDiff } from '../diff';
  import { renderMarkdown, stripAcpActivityMarkers } from '../markdown';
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
  let menuOpen = $state(false);
  let editingTitle = $state(false);
  let titleDraft = $state('');
  let dragOver = $state(false);
  let isNearBottom = $state(true);

  const chat = $derived(store.activeChat);
  const activeProject = $derived(store.activeProject);
  const isStreaming = $derived(store.isActiveChatStreaming);
  const latestToolCall = $derived(store.latestStreamingToolCall);
  const streamHtml = $derived(
    store.streamingContent ? renderMarkdown(stripAcpActivityMarkers(store.streamingContent)) : ''
  );
  const lastAssistantId = $derived.by(() => {
    for (let i = store.messages.length - 1; i >= 0; i--) {
      if (store.messages[i].role === 'assistant') return store.messages[i].id;
    }
    return null;
  });

  const diffFileCount = $derived(store.activeGitDiff?.files?.length ?? 0);
  const pendingApprovalCount = $derived(store.pendingApprovals.length);
  const drawerBadgeCount = $derived(diffFileCount + pendingApprovalCount);

  const trayApprovals = $derived(
    chat ? store.otherPendingApprovals : store.pendingApprovals.filter((a) => a.status === 'pending')
  );

  $effect(() => {
    // Auto-scroll when messages, streaming content, thoughts, tools, or cards grow
    void store.messages.length;
    void store.streamingContent;
    void store.streamingThoughts.length;
    void store.streamingPlan;
    void store.latestStreamingToolCall;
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

  function startTitleEdit() {
    if (!chat) return;
    titleDraft = chat.title;
    editingTitle = true;
  }

  async function saveTitle() {
    if (!chat) return;
    editingTitle = false;
    if (titleDraft.trim() && titleDraft.trim() !== chat.title) {
      await store.renameChat(chat.id, titleDraft.trim());
    }
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    const files = e.dataTransfer?.files;
    if (files && files.length > 0) {
      void composerRef?.addFiles(files);
    }
  }

  function formatJson(val: unknown): string {
    if (typeof val === 'string') return val;
    try {
      return JSON.stringify(val, null, 2);
    } catch {
      return String(val);
    }
  }

  function statusClass(status: string): string {
    const s = status.toLowerCase();
    if (s === 'completed' || s === 'done' || s === 'ok') return 'ok';
    if (s === 'failed' || s === 'error' || s === 'cancelled') return 'err';
    return 'pending';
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

<svelte:window onclick={() => (menuOpen = false)} />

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

    {#if !chat}
      <div class="empty-top-bar">
        <button
          type="button"
          class="hdr-pill-btn"
          class:active={store.contextDrawerOpen}
          aria-pressed={store.contextDrawerOpen}
          onclick={() => store.toggleContextDrawer()}
          title="Toggle Context & Diff drawer"
        >
          <PanelRight size={14} />
          <span>Context / Diff</span>
          {#if drawerBadgeCount > 0}
            <span class="hdr-badge">{drawerBadgeCount}</span>
          {/if}
        </button>
      </div>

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
      <header class="chat-header">
        <div class="header-left">
          {#if editingTitle}
            <input
              class="title-input"
              bind:value={titleDraft}
              aria-label="Chat title"
              onblur={() => void saveTitle()}
              onkeydown={(e) => {
                if (e.key === 'Enter') void saveTitle();
                else if (e.key === 'Escape') editingTitle = false;
              }}
            />
          {:else}
            <button
              type="button"
              class="title-btn"
              onclick={startTitleEdit}
              title="Click to rename chat"
            >
              {chat.title}
            </button>
          {/if}

          {#if activeProject}
            <span class="header-repo" title={activeProject.path || activeProject.name}>
              <span class="repo-dot" style:background={activeProject.color}></span>
              {activeProject.name}
            </span>
          {/if}

          {#if chat.branch || chat.worktree_path}
            <span
              class="header-branch"
              class:worktree={Boolean(chat.worktree_path)}
              title={chat.worktree_path
                ? `Worktree: ${chat.worktree_path}`
                : `Branch: ${chat.branch}`}
            >
              {#if chat.worktree_path}
                <GitFork size={11} />
              {:else}
                <GitBranch size={11} />
              {/if}
              <span class="header-branch-name">{chat.branch || 'worktree'}</span>
            </span>
          {/if}

          {#if chat.handoff_from_chat_id}
            <button
              type="button"
              class="handoff-origin-pill"
              onclick={() => void store.selectChat(chat.handoff_from_chat_id!)}
              title="Open source thread before handoff"
            >
              <ArrowRightLeft size={11} />
              <span>Handoff</span>
            </button>
          {/if}
        </div>

        <div class="header-right">
          <ModelPickerMenu compact placement="down" />

          <button
            type="button"
            class="hdr-pill-btn"
            onclick={() => (store.handoffModalOpen = true)}
            title="Hand off thread to another agent"
            aria-label="Hand off thread"
          >
            <ArrowRightLeft size={13} />
            <span>Hand off</span>
          </button>

          <button
            type="button"
            class="hdr-pill-btn"
            class:active={store.contextDrawerOpen}
            aria-pressed={store.contextDrawerOpen}
            onclick={() => store.toggleContextDrawer()}
            title="Toggle Context & Diff panel"
            aria-label="Toggle Context and Diff panel"
          >
            <PanelRight size={13} />
            <span>Context / Diff</span>
            {#if drawerBadgeCount > 0}
              <span class="hdr-badge">{drawerBadgeCount}</span>
            {/if}
          </button>

          <div class="menu-anchor">
            <button
              type="button"
              class="icon-btn"
              aria-haspopup="menu"
              aria-expanded={menuOpen}
              aria-label="Chat options"
              onclick={(e) => {
                e.stopPropagation();
                menuOpen = !menuOpen;
              }}
            >
              <MoreHorizontal size={16} />
            </button>

            {#if menuOpen}
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <div
                class="hdr-menu"
                role="menu"
                tabindex="-1"
                onclick={(e) => e.stopPropagation()}
                onkeydown={(e) => {
                  if (e.key === 'Escape') menuOpen = false;
                }}
              >
                <button
                  type="button"
                  class="hdr-menu-item"
                  role="menuitem"
                  onclick={() => {
                    menuOpen = false;
                    void store.resetChatContext(chat.id);
                  }}
                >
                  <RotateCcw size={13} />
                  <span>Reset session context</span>
                </button>
                <button
                  type="button"
                  class="hdr-menu-item"
                  role="menuitem"
                  onclick={() => {
                    menuOpen = false;
                    void store.clearChat(chat.id);
                  }}
                >
                  <Eraser size={13} />
                  <span>Clear messages</span>
                </button>
                <div class="hdr-sep"></div>
                <button
                  type="button"
                  class="hdr-menu-item danger"
                  role="menuitem"
                  onclick={() => {
                    menuOpen = false;
                    void store.deleteChat(chat.id);
                  }}
                >
                  <Trash2 size={13} />
                  <span>Delete chat</span>
                </button>
              </div>
            {/if}
          </div>
        </div>
      </header>

      <div
        bind:this={scrollEl}
        class="messages-scroll"
        onscroll={handleScroll}
        aria-live="polite"
      >
        <div class="messages-inner">
          {#each store.messages as msg (msg.id)}
            <MessageItem message={msg} isLastAssistant={msg.id === lastAssistantId} />
          {/each}

          {#if isStreaming}
            <article class="streaming-row" aria-label="Assistant responding">
              {#if store.streamingPlan.length > 0}
                <TaskPlanCard entries={store.streamingPlan} live />
              {/if}

              {#if store.streamingThoughts.length > 0}
                <details class="live-details" open>
                  <summary>
                    <Brain size={13} />
                    <span>Thinking ({store.streamingThoughts.length})</span>
                  </summary>
                  <div class="live-thoughts selectable">
                    {#each store.streamingThoughts as thought, idx (idx)}
                      <p>{thought}</p>
                    {/each}
                  </div>
                </details>
              {/if}

              {#if latestToolCall}
                <div class="live-tools" aria-label="Most recent tool call">
                  <details class="live-details">
                    <summary>
                      <Wrench size={12} aria-hidden="true" />
                      <span class="live-tool-title">{latestToolCall.title || latestToolCall.id}</span>
                      {#if latestToolCall.kind}
                        <span class="live-tool-kind">{latestToolCall.kind}</span>
                      {/if}
                      {#if latestToolCall.status}
                        <span class={`live-tool-status ${statusClass(latestToolCall.status)}`}>
                          {latestToolCall.status}
                        </span>
                      {/if}
                    </summary>
                    <div class="live-tool-body selectable">
                      {#if latestToolCall.input !== undefined && latestToolCall.input !== null}
                        <pre>{formatJson(latestToolCall.input)}</pre>
                      {/if}
                      {#if latestToolCall.output !== undefined && latestToolCall.output !== null}
                        <pre>{formatJson(latestToolCall.output)}</pre>
                      {/if}
                      {#if latestToolCall.diff}
                        {#if isUnifiedDiff(latestToolCall.diff)}
                          <GitDiffView rawDiff={latestToolCall.diff} compact maxHeight="280px" />
                        {:else}
                          <pre>{latestToolCall.diff}</pre>
                        {/if}
                      {/if}
                    </div>
                  </details>
                </div>
              {/if}

              {#if streamHtml}
                <div class="md-content streaming-content selectable">{@html streamHtml}</div>
              {:else}
                <div class="streaming-dots"><TypingDots /></div>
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
        <div class="composer-dock-inner">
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

  .empty-top-bar {
    min-height: 48px;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    padding: 0 14px;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .empty-top-bar :global(button) {
    -webkit-app-region: no-drag;
  }

  .drop-overlay {
    position: absolute;
    inset: 12px;
    border-radius: 12px;
    border: 2px dashed var(--accent-color);
    background: rgba(16, 16, 18, 0.82);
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

  .chat-header {
    height: 52px;
    padding: 0 14px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .chat-header :global(button),
  .chat-header :global(input),
  .chat-header :global([role='menu']),
  .chat-header .menu-anchor {
    -webkit-app-region: no-drag;
  }

  .header-left,
  .header-right {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .header-right {
    flex-shrink: 0;
  }

  .title-btn {
    border: none;
    background: transparent;
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 600;
    padding: 4px 6px;
    border-radius: 6px;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 280px;
  }

  .title-btn:hover {
    background: var(--bg-surface-hover);
  }

  .title-input {
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 600;
    outline: none;
    width: 220px;
  }

  .header-repo {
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
  }

  .repo-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .header-branch {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    max-width: 210px;
    white-space: nowrap;
  }

  .header-branch.worktree {
    color: var(--accent-color);
    background: var(--accent-soft);
    border-color: var(--accent-border);
  }

  .header-branch-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .handoff-origin-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .hdr-pill-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 25px;
    padding: 0 8px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .hdr-pill-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .hdr-pill-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .hdr-badge {
    font-size: 10px;
    font-weight: 600;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-color);
    color: #fff;
  }

  .menu-anchor {
    position: relative;
  }

  .icon-btn {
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
  }

  .icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .hdr-menu {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    min-width: 190px;
    padding: 5px;
    border-radius: 10px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
    z-index: 200;
  }

  .hdr-menu-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    cursor: pointer;
    text-align: left;
  }

  .hdr-menu-item:hover {
    background: var(--bg-surface-hover);
  }

  .hdr-menu-item.danger {
    color: var(--danger);
  }

  .hdr-sep {
    height: 1px;
    background: var(--border-subtle);
    margin: 4px;
  }

  .messages-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 12px 20px 24px;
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

  .live-details {
    border: 1px solid var(--border-subtle);
    border-radius: 10px;
    background: var(--bg-surface);
    padding: 7px 10px;
    font-size: 12px;
  }

  .live-details summary {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    color: var(--text-secondary);
    font-weight: 500;
  }

  .live-thoughts {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .live-thoughts p {
    margin: 0;
    white-space: pre-wrap;
    line-height: 1.45;
  }

  .live-tools {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .live-tool-title {
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .live-tool-kind {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg-surface-hover);
    color: var(--text-secondary);
  }

  .live-tool-status {
    margin-left: auto;
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 999px;
  }

  .live-tool-status.ok {
    background: rgba(34, 197, 94, 0.14);
    color: #22c55e;
  }

  .live-tool-status.err {
    background: rgba(229, 72, 77, 0.14);
    color: var(--danger);
  }

  .live-tool-status.pending {
    background: var(--accent-soft);
    color: var(--accent-color);
  }

  .live-tool-body {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .live-tool-body pre {
    margin: 0;
    padding: 7px 8px;
    border-radius: 7px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
    font-family: var(--font-mono);
    font-size: 11px;
    overflow-x: auto;
    max-height: 180px;
  }

  .streaming-content {
    font-size: 14px;
    line-height: 1.6;
    color: var(--text-primary);
  }

  .streaming-dots {
    padding: 6px 0;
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
    padding: 8px 20px 16px;
    flex-shrink: 0;
  }

  .composer-dock-inner {
    max-width: 760px;
    margin: 0 auto;
  }
</style>
