<script lang="ts">
  import {
    Hash,
    CheckCircle2,
    CircleDot,
    Archive,
    Users,
    Sparkles,
    PanelRight,
    Plus,
    X,
    Smile,
    Reply,
    Copy,
    MoreHorizontal,
    FileText,
    Crown,
    ArrowUpRight,
    ArrowDown,
    UserMinus,
    Upload,
    RefreshCw,
    Pencil,
    Trash2,
    Square,
    GitBranch,
    ChevronDown,
    MessageSquare,
    Zap,
    ShieldAlert,
    Folder,
    Globe
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import ThreadComposer from './ThreadComposer.svelte';
  import SideThreadPane from './SideThreadPane.svelte';
  import MessageSummaryCard from './MessageSummaryCard.svelte';
  import HandoffCard from './HandoffCard.svelte';
  import StatusUpdateCard from './StatusUpdateCard.svelte';
  import DecisionNeededCard from './DecisionNeededCard.svelte';
  import DecisionsPanel from './DecisionsPanel.svelte';
  import ArtifactCard from './ArtifactCard.svelte';
  import { store } from '../stores/app.svelte';
  import { resolveAttachmentUrl } from '../api';
  import { isLargeMessage } from '../messageSummary';
  import {
    formatClockTime,
    formatMessageTimestamp,
    renderThreadMarkdown,
    handleMarkdownClickEvent
  } from '../markdown';
  import { formatModelBadge, type ModelBadge } from '../models';
  import type { ThreadMessage } from '../types';

  let scrollEl: HTMLDivElement | undefined = $state();
  let participantsOpen = $state(false);
  let statusMenuOpen = $state(false);
  let sideThreadsOpen = $state(false);
  let creatingSideThread = $state(false);
  let newSideTitle = $state('');
  let newSideTopic = $state('');
  let creatingSideBusy = $state(false);
  let expandedMsgIds = $state<Record<string, boolean>>({});
  let decisionsPanelOpen = $state(false);
  let decisionsPanelDismissed = $state(false);
  let msgMenu = $state<{ msg: ThreadMessage; x: number; y: number } | null>(null);
  let topicDraft = $state('');
  let editingTopic = $state(false);
  let titleDraft = $state('');
  let editingTitle = $state(false);
  let editingMsgId = $state<string | null>(null);
  let editingMsgDraft = $state('');
  let dragOver = $state(false);
  let isNearBottom = $state(true);
  let lastThreadId: string | null = null;

  const quickEmojis = ['👍', '🔥', '✅', '👀', '🎉'];

  const thread = $derived(store.activeThread);
  const isAcpSwarm = $derived(
    store.isAntigravity &&
      thread?.execution_mode === 'acp_swarm' &&
      !thread?.parent_thread_id &&
      !thread?.decision_id
  );
  const pendingPermissions = $derived(
    thread && isAcpSwarm ? (store.pendingAcpPermissions[thread.id] ?? []) : []
  );
  const shortAcpSessionId = $derived.by(() => {
    const sid = thread?.acp_session_id;
    if (!sid) return null;
    return sid.length > 10 ? sid.slice(0, 8) : sid;
  });
  let respondingPermIds = $state<Record<string, boolean>>({});
  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const workingBots = $derived(thread ? store.getThreadWorkingBots(thread.id) : []);
  const workingBotIdSet = $derived(
    new Set(workingBots.map((b) => b.bot_id).filter((id): id is string => Boolean(id)))
  );
  const isStreaming = $derived(
    thread !== null &&
      (store.isThreadStreaming(thread.id) ||
        store.activeThreadThinkingBot !== null ||
        workingBots.length > 0)
  );

  const participantIdSet = $derived(
    new Set((thread?.participants ?? []).map((p) => p.bot_id))
  );

  const invitableBots = $derived(
    store.bots.filter((b) => !participantIdSet.has(b.id))
  );

  const invitableTeams = $derived(
    store.teams.filter((t) => t.members.some((m) => !participantIdSet.has(m.bot_id)))
  );

  const attachedProjectIds = $derived(
    new Set((thread?.projects ?? []).map((p) => p.id))
  );

  const attachableProjects = $derived(
    store.projects.filter((p) => !attachedProjectIds.has(p.id))
  );

  const openDecisionsCount = $derived(
    store.threadDecisions.filter((d) => d.status !== 'resolved').length
  );
  const resolvedDecisionsCount = $derived(
    store.threadDecisions.filter((d) => d.status === 'resolved').length
  );
  const showDecisionsPanel = $derived(
    (store.threadDecisions.length > 0 && !decisionsPanelDismissed) || decisionsPanelOpen
  );

  // Defensively filter out any legacy raw bot-to-bot chatter from the main thread stream
  const visibleMessages = $derived(
    store.threadMessages.filter((msg) => {
      const kind = msg.metadata?.kind;
      if (kind === 'handoff_response') return false;
      if (
        msg.metadata?.swarm_board_seq !== undefined &&
        kind !== 'status_update' &&
        kind !== 'decision_needed'
      ) {
        return false;
      }
      return true;
    })
  );

  function isCardOnlyMessage(msg: ThreadMessage): boolean {
    const kind = msg.metadata?.kind;
    return (
      kind === 'status_update' ||
      kind === 'decision_needed' ||
      kind === 'handoff_pickup' ||
      kind === 'decision_resolved'
    );
  }

  // Sync drafts & scroll state when active thread changes
  $effect(() => {
    const id = thread?.id ?? null;
    topicDraft = thread?.topic ?? '';
    titleDraft = thread?.title ?? '';
    editingTopic = false;
    editingTitle = false;
    if (id !== lastThreadId) {
      lastThreadId = id;
      editingMsgId = null;
      isNearBottom = true;
      statusMenuOpen = false;
      sideThreadsOpen = false;
      creatingSideThread = false;
      expandedMsgIds = {};
      decisionsPanelOpen = false;
      decisionsPanelDismissed = false;
      if (scrollEl && !store.highlightMessageId) {
        requestAnimationFrame(() => {
          if (scrollEl) scrollEl.scrollTop = scrollEl.scrollHeight;
        });
      }
    }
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

  // Auto-scroll to bottom only when user is near bottom
  $effect(() => {
    void visibleMessages.length;
    void store.activeThreadStreamingText;
    void store.activeThreadThinkingBot;
    void workingBots.length;
    void pendingPermissions.length;
    if (scrollEl && isNearBottom && !store.highlightMessageId) {
      requestAnimationFrame(() => {
        if (scrollEl && isNearBottom) {
          scrollEl.scrollTop = scrollEl.scrollHeight;
        }
      });
    }
  });

  async function handleAcpPermission(
    threadId: string,
    requestId: string,
    outcome: 'selected' | 'cancelled',
    optionId?: string | null
  ) {
    if (respondingPermIds[requestId]) return;
    respondingPermIds = { ...respondingPermIds, [requestId]: true };
    try {
      await store.respondAcpPermission(threadId, requestId, outcome, optionId ?? null);
    } catch {
      // toast handled in store
    } finally {
      const next = { ...respondingPermIds };
      delete next[requestId];
      respondingPermIds = next;
    }
  }

  // Scroll to highlighted message when jumped from SearchModal
  $effect(() => {
    const targetId = store.highlightMessageId;
    void store.threadMessages.length;
    if (!targetId || !scrollEl) return;
    requestAnimationFrame(() => {
      const el = scrollEl?.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(targetId)}"]`);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
    });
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
    const bot = botId ? store.bots.find((b) => b.id === botId) : null;
    if (bot) {
      return formatModelBadge(bot, store.settings, store.providerModels);
    }
    if (fallbackProvider) {
      return formatModelBadge({ provider: fallbackProvider, model: null }, store.settings, store.providerModels);
    }
    return null;
  }

  function isCompactWithPrev(idx: number): boolean {
    if (idx === 0) return false;
    const prev = visibleMessages[idx - 1];
    const curr = visibleMessages[idx];
    if (!prev || !curr) return false;
    if (curr.sender_type === 'system' || prev.sender_type === 'system') return false;
    if (isCardOnlyMessage(curr) || isCardOnlyMessage(prev)) return false;
    if (curr.reply_to_id) return false;
    if (prev.sender_type !== curr.sender_type) return false;
    if (prev.sender_bot_id !== curr.sender_bot_id) return false;
    if (prev.sender_name !== curr.sender_name) return false;
    const diff = new Date(curr.created_at).getTime() - new Date(prev.created_at).getTime();
    return diff >= 0 && diff < 1000 * 60 * 5;
  }

  function shouldShowDaySep(idx: number): boolean {
    if (idx === 0) return true;
    const prev = visibleMessages[idx - 1];
    const curr = visibleMessages[idx];
    if (!prev || !curr) return false;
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
    return visibleMessages.find((m) => m.id === replyId) ?? null;
  }

  function openMsgMenu(x: number, y: number, msg: ThreadMessage) {
    participantsOpen = false;
    statusMenuOpen = false;
    sideThreadsOpen = false;
    msgMenu = {
      msg,
      x: Math.max(8, Math.min(x, window.innerWidth - 230)),
      y: Math.max(8, Math.min(y, window.innerHeight - 330))
    };
  }

  function toggleExpandMsg(msgId: string) {
    expandedMsgIds = { ...expandedMsgIds, [msgId]: !expandedMsgIds[msgId] };
  }

  function toggleDecisionsPanel() {
    if (showDecisionsPanel) {
      decisionsPanelOpen = false;
      if (store.threadDecisions.length > 0) {
        decisionsPanelDismissed = true;
      }
    } else {
      decisionsPanelDismissed = false;
      decisionsPanelOpen = true;
    }
  }

  function jumpToLocalMessage(msgId: string) {
    if (!scrollEl || !msgId) return;
    store.highlightMessageId = msgId;
    requestAnimationFrame(() => {
      const el = scrollEl?.querySelector<HTMLElement>(`[data-msg-id="${CSS.escape(msgId)}"]`);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'center' });
      }
    });
    setTimeout(() => {
      if (store.highlightMessageId === msgId) {
        store.highlightMessageId = null;
      }
    }, 2400);
  }

  async function submitNewSideThread() {
    if (!thread || creatingSideBusy) return;
    const title = newSideTitle.trim();
    if (!title) return;
    creatingSideBusy = true;
    try {
      await store.createSideThread(thread.id, {
        title,
        topic: newSideTopic.trim() || undefined
      });
      newSideTitle = '';
      newSideTopic = '';
      creatingSideThread = false;
      sideThreadsOpen = false;
    } catch (e: any) {
      store.showToast(e?.message || 'Failed to create side thread');
    } finally {
      creatingSideBusy = false;
    }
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
      await store.editThreadMessage(msg.id, trimmed);
    }
  }

  async function saveTitle() {
    if (!thread) return;
    editingTitle = false;
    const next = titleDraft.trim();
    if (next && next !== thread.title) {
      await store.updateThread(thread.id, { title: next });
      store.showToast('Thread title updated');
    } else {
      titleDraft = thread.title;
    }
  }

  async function saveTopic() {
    if (!thread) return;
    editingTopic = false;
    const next = topicDraft.trim();
    if (next !== thread.topic) {
      await store.updateThread(thread.id, { topic: next });
      store.showToast('Thread topic updated');
    }
  }

  async function setThreadStatus(status: 'active' | 'resolved' | 'archived') {
    if (!thread || thread.status === status) {
      statusMenuOpen = false;
      return;
    }
    statusMenuOpen = false;
    await store.updateThread(thread.id, { status });
    const label =
      status === 'resolved'
        ? 'Thread marked resolved'
        : status === 'archived'
          ? 'Thread archived'
          : 'Thread reopened';
    store.showToast(label);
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
      await store.uploadDroppedFiles(e.dataTransfer.files, 'thread');
    }
  }
</script>

<svelte:window
  onclick={() => {
    participantsOpen = false;
    statusMenuOpen = false;
    sideThreadsOpen = false;
    msgMenu = null;
  }}
/>

<section class="thread-shell">
  {#if thread}
    <div
      class="thread-main"
      role="region"
      aria-label="Thread"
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
      <!-- Slack-like Room Header -->
      <header class="thread-header">
        <div class="header-left">
          <button
            class="slug-row slug-row-btn"
            onclick={(e) => {
              e.stopPropagation();
              participantsOpen = false;
              statusMenuOpen = false;
              msgMenu = null;
              sideThreadsOpen = !sideThreadsOpen;
              if (!sideThreadsOpen) creatingSideThread = false;
            }}
            title="View or start side threads"
          >
            <span class="hash-badge"><Hash size={15} strokeWidth={2.2} /></span>
            <h2 class="thread-slug">{thread.slug}</h2>
            {#if thread.title && thread.title.toLowerCase() !== thread.slug.toLowerCase()}
              <span class="thread-title-sep">·</span>
              <span class="thread-title">{thread.title}</span>
            {/if}
            <ChevronDown size={13} class="slug-caret" />
          </button>
          {#if thread.topic}
            <p class="thread-topic-line">{thread.topic}</p>
          {/if}
        </div>

        <div class="header-actions">
          {#if (thread.projects?.length ?? 0) > 0}
            {#each (thread.projects ?? []).slice(0, 2) as proj (proj.id)}
              <button
                type="button"
                class="project-hdr-pill"
                title="{proj.name} — {proj.path}"
                onclick={() => (store.threadInfoOpen = true)}
              >
                <span class="project-hdr-ico" style:color={proj.color}><Folder size={12} /></span>
                <span>{proj.name}</span>
              </button>
            {/each}
          {/if}

          {#if isAcpSwarm}
            <span
              class="acp-swarm-pill"
              title={thread.acp_session_id
                ? `Antigravity ACP Swarm · Session ${thread.acp_session_id}`
                : 'Antigravity ACP Swarm (session starts on first message)'}
            >
              <Zap size={12} />
              <span>ACP Swarm</span>
              {#if shortAcpSessionId}
                <span class="acp-session-badge">{shortAcpSessionId}</span>
              {/if}
            </span>

            {#if isStreaming}
              <button
                type="button"
                class="stop-swarm-btn"
                onclick={() => store.cancelAcpTurn(thread.id)}
                title="Stop Antigravity Swarm turn"
              >
                <Square size={11} fill="currentColor" />
                <span>Stop Swarm</span>
              </button>
            {/if}
          {/if}

          <div class="status-anchor">
            <button
              class="status-pill"
              class:resolved={thread.status === 'resolved'}
              class:archived={thread.status === 'archived'}
              onclick={(e) => {
                e.stopPropagation();
                participantsOpen = false;
                msgMenu = null;
                statusMenuOpen = !statusMenuOpen;
              }}
              title="Change thread status"
            >
              {#if thread.status === 'resolved'}
                <CheckCircle2 size={13} />
                <span>Resolved</span>
              {:else if thread.status === 'archived'}
                <Archive size={13} />
                <span>Archived</span>
              {:else}
                <CircleDot size={13} />
                <span>Active</span>
              {/if}
            </button>

            {#if statusMenuOpen}
              <div
                class="status-dropdown"
                role="menu"
                tabindex="-1"
                onclick={(e) => e.stopPropagation()}
                onkeydown={(e) => e.key === 'Escape' && (statusMenuOpen = false)}
              >
                <button
                  class="status-opt"
                  class:selected={thread.status === 'active'}
                  onclick={() => setThreadStatus('active')}
                >
                  <CircleDot size={13} />
                  <span>Active</span>
                </button>
                <button
                  class="status-opt"
                  class:selected={thread.status === 'resolved'}
                  onclick={() => setThreadStatus('resolved')}
                >
                  <CheckCircle2 size={13} />
                  <span>Resolved</span>
                </button>
                <button
                  class="status-opt"
                  class:selected={thread.status === 'archived'}
                  onclick={() => setThreadStatus('archived')}
                >
                  <Archive size={13} />
                  <span>Archived</span>
                </button>
              </div>
            {/if}
          </div>

          <div class="part-anchor">
            <button
              class="participants-btn"
              class:has-working={workingBots.length > 0}
              onclick={(e) => {
                e.stopPropagation();
                msgMenu = null;
                participantsOpen = !participantsOpen;
              }}
              title={workingBots.length > 0
                ? `Working: ${workingBots.map((b) => b.name).join(', ')}`
                : 'Manage thread participants'}
            >
              <div class="avatar-stack">
                {#each thread.participants.slice(0, 4) as p (p.bot_id)}
                  {@const pWorking = workingBotIdSet.has(p.bot_id)}
                  <span class="stack-item" class:is-working={pWorking}>
                    <BotAvatar
                      shape={p.shape}
                      color={p.color}
                      size={20}
                      outlined={true}
                      animate={pWorking ? 'think' : 'none'}
                    />
                  </span>
                {/each}
              </div>
              <span class="part-count">{thread.participants.length}</span>
            </button>

            {#if participantsOpen}
              <div
                class="participants-popover"
                role="dialog"
                tabindex="-1"
                onclick={(e) => e.stopPropagation()}
                onkeydown={(e) => e.key === 'Escape' && (participantsOpen = false)}
              >
                <div class="pop-title">
                  <Users size={14} />
                  <span>Participants ({thread.participants.length})</span>
                </div>

                <div class="pop-list">
                  {#each thread.participants as p (p.bot_id)}
                    {@const pBadge = getBotModelBadge(p.bot_id, p.provider)}
                    {@const pWorking = workingBotIdSet.has(p.bot_id)}
                    <div class="pop-row" class:is-working={pWorking}>
                      <BotAvatar
                        shape={p.shape}
                        color={p.color}
                        size={24}
                        animate={pWorking ? 'think' : 'none'}
                      />
                      <div class="pop-info">
                        <span class="pop-name">
                          {p.name}
                          {#if p.is_lead}
                            <span class="lead-tag">Lead</span>
                          {/if}
                          {#if pWorking}
                            <span class="working-pill">
                              <span class="working-dot" aria-hidden="true"></span>
                              <span>Working</span>
                            </span>
                          {/if}
                        </span>
                        {#if pBadge}
                          <span class="pop-sub">{pBadge.label}</span>
                        {/if}
                      </div>
                      {#if thread.participants.length > 1}
                        <button
                          class="pop-icon-btn danger"
                          title="Remove from thread"
                          onclick={() => store.removeThreadParticipant(thread.id, p.bot_id)}
                        >
                          <UserMinus size={13} />
                        </button>
                      {/if}
                    </div>
                  {/each}
                </div>

                {#if invitableTeams.length > 0}
                  <div class="pop-divider"></div>
                  <div class="pop-subtitle">Add a team</div>
                  <div class="pop-list">
                    {#each invitableTeams as team (team.id)}
                      {@const remaining = team.members.filter((m) => !participantIdSet.has(m.bot_id)).length}
                      <button
                        class="pop-add-row"
                        onclick={() => store.addTeamToThread(thread.id, team)}
                      >
                        <span class="pop-team-dot" style:background={team.color}></span>
                        <span class="pop-name">{team.name}</span>
                        <span class="pop-team-rem">+{remaining}</span>
                        <span class="add-plus"><Plus size={13} /></span>
                      </button>
                    {/each}
                  </div>
                {/if}

                {#if invitableBots.length > 0}
                  <div class="pop-divider"></div>
                  <div class="pop-subtitle">Add bot to thread</div>
                  <div class="pop-list">
                    {#each invitableBots as b (b.id)}
                      <button
                        class="pop-add-row"
                        onclick={() => store.addThreadParticipant(thread.id, b.id)}
                      >
                        <BotAvatar shape={b.shape} color={b.color} size={22} />
                        <span class="pop-name">{b.name}</span>
                        <span class="add-plus"><Plus size={13} /></span>
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          </div>

          <div class="side-threads-anchor">
            <button
              class="hdr-btn side-threads-btn"
              class:active={store.activeSideThreadId !== null || sideThreadsOpen}
              onclick={(e) => {
                e.stopPropagation();
                participantsOpen = false;
                statusMenuOpen = false;
                msgMenu = null;
                sideThreadsOpen = !sideThreadsOpen;
                if (!sideThreadsOpen) creatingSideThread = false;
              }}
              title="Side Threads"
            >
              <GitBranch size={14} />
              <span>Side Threads</span>
              {#if store.sideThreads.length > 0}
                <span class="st-count-badge">{store.sideThreads.length}</span>
              {/if}
            </button>

            {#if sideThreadsOpen}
              <div
                class="side-threads-popover"
                role="dialog"
                tabindex="-1"
                onclick={(e) => e.stopPropagation()}
                onkeydown={(e) => e.key === 'Escape' && (sideThreadsOpen = false)}
              >
                <div class="st-pop-head">
                  <span class="st-pop-title">
                    <GitBranch size={13} />
                    <span>Side Threads ({store.sideThreads.length})</span>
                  </span>
                  <button
                    class="st-new-btn"
                    onclick={() => (creatingSideThread = !creatingSideThread)}
                  >
                    <Plus size={12} />
                    <span>New side thread</span>
                  </button>
                </div>

                {#if creatingSideThread}
                  <div class="st-create-form">
                    <!-- svelte-ignore a11y_autofocus -->
                    <input
                      class="st-input selectable"
                      autofocus
                      placeholder="Side thread title..."
                      bind:value={newSideTitle}
                      onkeydown={(e) => {
                        if (e.key === 'Enter') submitNewSideThread();
                        if (e.key === 'Escape') creatingSideThread = false;
                      }}
                    />
                    <input
                      class="st-input selectable"
                      placeholder="Goal or topic (optional)"
                      bind:value={newSideTopic}
                      onkeydown={(e) => {
                        if (e.key === 'Enter') submitNewSideThread();
                        if (e.key === 'Escape') creatingSideThread = false;
                      }}
                    />
                    <div class="st-form-actions">
                      <button class="btn-ghost" onclick={() => (creatingSideThread = false)}>Cancel</button>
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

                {#if store.sideThreads.length === 0}
                  <div class="st-empty">
                    No side threads yet. Click any long message or start one above.
                  </div>
                {:else}
                  <div class="st-list">
                    {#each store.sideThreads as st (st.id)}
                      <button
                        class="st-row"
                        class:active={store.activeSideThreadId === st.id}
                        onclick={() => {
                          sideThreadsOpen = false;
                          store.openSideThread(st.id);
                        }}
                      >
                        <div class="st-row-body">
                          <span class="st-row-title">{st.title}</span>
                          {#if st.last_message_preview || st.topic}
                            <span class="st-row-sub">{st.last_message_preview || st.topic}</span>
                          {/if}
                        </div>
                        {#if (st.message_count ?? 0) > 0}
                          <span class="st-row-count">{st.message_count}</span>
                        {/if}
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>
            {/if}
          </div>

          <button
            class="hdr-btn decisions-hdr-pill"
            class:active={showDecisionsPanel}
            class:has-open={openDecisionsCount > 0}
            class:all-done={openDecisionsCount === 0 && resolvedDecisionsCount > 0}
            onclick={toggleDecisionsPanel}
            title="Toggle decisions breakdown"
          >
            {#if openDecisionsCount > 0}
              <CircleDot size={13} color="#f59e0b" />
            {:else if resolvedDecisionsCount > 0}
              <CheckCircle2 size={13} color="#22c55e" />
            {:else}
              <CircleDot size={13} />
            {/if}
            <span>Decisions</span>
            {#if store.threadDecisions.length > 0}
              <span class="dec-pill-count">
                {openDecisionsCount > 0 ? openDecisionsCount : resolvedDecisionsCount}
              </span>
            {/if}
          </button>

          <button
            class="hdr-btn"
            disabled={store.summarizingThread}
            onclick={() => store.summarizeActiveThread()}
            title="Ask Chief of Staff to summarize this thread"
          >
            <Sparkles size={14} />
            <span>{store.summarizingThread ? 'Summarizing…' : 'Summarize'}</span>
          </button>

          <button
            type="button"
            class="hdr-btn viewer-hdr-btn"
            class:active={store.viewerOpen}
            onclick={() => store.toggleViewer()}
            title="Toggle Website & Artifact Viewer (⌘E)"
          >
            <Globe size={14} />
            <span>Viewer</span>
            {#if store.artifacts.length > 0 || store.viewerTabs.length > 0}
              <span class="viewer-hdr-badge">
                {store.artifacts.length || store.viewerTabs.length}
              </span>
            {/if}
          </button>

          <button
            class="hdr-icon-btn"
            class:active={store.threadInfoOpen}
            onclick={() => (store.threadInfoOpen = !store.threadInfoOpen)}
            title="Thread info"
            aria-label="Toggle thread info drawer"
          >
            <PanelRight size={16} />
          </button>
        </div>
      </header>

      {#if showDecisionsPanel}
        <div class="decisions-pin-wrap">
          <DecisionsPanel
            decisions={store.threadDecisions}
            mode="main"
            activeDecisionId={store.activeDecisionId}
            onSelectDecision={(d) => store.openDecisionSubChat(d.id)}
            onCreateDecision={async (title, summary) => {
              await store.createDecision(title, summary);
              decisionsPanelDismissed = false;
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
      {/if}

      <!-- Slack-style Left-Aligned Message Stream -->
      <div class="thread-scroll" bind:this={scrollEl} onscroll={handleScroll}>
        <div class="thread-stream">
          {#if visibleMessages.length === 0}
            <div class="empty-thread">
              <div class="empty-hash"><Hash size={24} /></div>
              <h3>Welcome to #{thread.slug}</h3>
              <p>
                {thread.topic || "Give your bots a goal here. You'll only see status updates and decisions that need your input."}
              </p>
            </div>
          {/if}

          {#each visibleMessages as msg, idx (msg.id)}
            {#if shouldShowDaySep(idx)}
              <div class="day-divider">
                <span>{formatMessageTimestamp(msg.created_at)}</span>
              </div>
            {/if}

            {#if msg.metadata?.kind === 'status_update'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <StatusUpdateCard
                  senderName={msg.sender_name}
                  senderShape={msg.sender_shape}
                  senderColor={msg.sender_color}
                  timestamp={formatClockTime(msg.created_at)}
                  status={msg.metadata.status}
                  summary={msg.metadata.summary || msg.content}
                />
                {#if (msg.artifacts?.length ?? 0) > 0}
                  <div class="artifacts-wrap">
                    {#each msg.artifacts ?? [] as art (art.id)}
                      <ArtifactCard artifact={art} />
                    {/each}
                  </div>
                {/if}
              </div>
            {:else if msg.metadata?.kind === 'decision_needed'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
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
                {#if (msg.artifacts?.length ?? 0) > 0}
                  <div class="artifacts-wrap">
                    {#each msg.artifacts ?? [] as art (art.id)}
                      <ArtifactCard artifact={art} />
                    {/each}
                  </div>
                {/if}
              </div>
            {:else if msg.metadata?.kind === 'handoff_pickup'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <HandoffCard
                  metadata={msg.metadata}
                  fallbackText={msg.content}
                />
                {#if (msg.artifacts?.length ?? 0) > 0}
                  <div class="artifacts-wrap">
                    {#each msg.artifacts ?? [] as art (art.id)}
                      <ArtifactCard artifact={art} />
                    {/each}
                  </div>
                {/if}
              </div>
            {:else if msg.metadata?.kind === 'decision_resolved'}
              <div
                class="system-card-row"
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
              >
                <div class="decision-resolved-card">
                  <div class="drc-head">
                    <span class="drc-icon" aria-hidden="true">
                      <CheckCircle2 size={15} color="#22c55e" />
                    </span>
                    <span class="drc-label">Decision Resolved</span>
                    <span class="drc-title">
                      {msg.metadata.decision_title || msg.metadata.title || 'Decision'}
                    </span>
                  </div>
                  {#if msg.metadata.resolution || msg.content}
                    <p class="drc-body">{msg.metadata.resolution || msg.content}</p>
                  {/if}
                  {#if msg.metadata.decision_id}
                    <div class="drc-footer">
                      <button
                        type="button"
                        class="drc-btn"
                        onclick={() => store.openDecisionSubChat(msg.metadata!.decision_id)}
                      >
                        <MessageSquare size={12} />
                        <span>View sub-chat</span>
                      </button>
                    </div>
                  {/if}
                </div>
              </div>
            {:else if msg.sender_type === 'system'}
              <div class="system-row" data-msg-id={msg.id}>
                <span class="system-pill">{msg.content}</span>
              </div>
            {:else}
              {@const compact = isCompactWithPrev(idx)}
              {@const replySource = findReplySource(msg.reply_to_id)}
              {@const badge =
                msg.sender_type === 'bot'
                  ? getBotModelBadge(msg.sender_bot_id, msg.sender_provider)
                  : null}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="slack-row"
                class:compact
                class:msg-highlight={store.highlightMessageId === msg.id}
                data-msg-id={msg.id}
                oncontextmenu={(e) => {
                  e.preventDefault();
                  openMsgMenu(e.clientX, e.clientY, msg);
                }}
              >
                <div class="gutter">
                  {#if !compact}
                    {#if msg.sender_type === 'user'}
                      <div class="user-av">{store.settings.user_initials}</div>
                    {:else}
                      <BotAvatar
                        shape={msg.sender_shape || 'hexagon'}
                        color={msg.sender_color || '#4d9bff'}
                        size={34}
                        expression={msg.sender_bot_id && store.happyBotId === msg.sender_bot_id ? 'happy' : 'neutral'}
                      />
                    {/if}
                  {:else}
                    <span class="hover-time">{formatClockTime(msg.created_at)}</span>
                  {/if}
                </div>

                <div class="body-col">
                  {#if !compact}
                    <div class="speaker-line">
                      <span class="speaker-name">{msg.sender_name}</span>
                      {#if badge}
                        <span class="engine-badge" data-kind={badge.kind}>
                          {badge.label}
                        </span>
                      {/if}
                      <span class="msg-time">{formatClockTime(msg.created_at)}</span>
                    </div>
                  {/if}

                  {#if msg.metadata?.kind === 'side_thread_decision' && msg.metadata?.side_thread_id}
                    <button
                      class="decision-chip"
                      onclick={() => store.openSideThread(msg.metadata!.side_thread_id)}
                      title="Reopen side thread"
                    >
                      <GitBranch size={12} />
                      <span>Decision from "{msg.metadata.side_thread_title || 'side thread'}"</span>
                    </button>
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
                          if (e.key === 'Escape') editingMsgId = null;
                        }}
                      ></textarea>
                      <div class="inline-edit-actions">
                        <button class="btn-ghost" onclick={() => (editingMsgId = null)}>Cancel</button>
                        <button class="btn-primary" onclick={() => saveEditMsg(msg)}>Save</button>
                      </div>
                    </div>
                  {:else if msg.metadata?.kind === 'handoff_pickup'}
                    <div class="card-msg-wrap">
                      <HandoffCard
                        metadata={msg.metadata}
                        fallbackText={msg.content}
                        onJumpToSource={jumpToLocalMessage}
                        onOpenSideThread={() => store.openSideThreadForMessage(msg)}
                      />
                    </div>
                  {:else if msg.metadata?.kind === 'decision_resolved'}
                    <div class="card-msg-wrap">
                      <div class="decision-resolved-card">
                        <div class="drc-head">
                          <span class="drc-icon" aria-hidden="true">
                            <CheckCircle2 size={15} color="#22c55e" />
                          </span>
                          <span class="drc-label">Decision Resolved</span>
                          <span class="drc-title">
                            {msg.metadata.decision_title || msg.metadata.title || 'Decision'}
                          </span>
                        </div>
                        {#if msg.metadata.resolution || msg.content}
                          <p class="drc-body">{msg.metadata.resolution || msg.content}</p>
                        {/if}
                        {#if msg.metadata.decision_id}
                          <div class="drc-footer">
                            <button
                              type="button"
                              class="drc-btn"
                              onclick={() => store.openDecisionSubChat(msg.metadata!.decision_id)}
                            >
                              <MessageSquare size={12} />
                              <span>View sub-chat</span>
                            </button>
                          </div>
                        {/if}
                      </div>
                    </div>
                  {:else if msg.content && isLargeMessage(msg.content)}
                    {@const expanded = !!expandedMsgIds[msg.id]}
                    {@const openDec = msg.open_decision_count ?? 0}
                    {@const totalDec = msg.decision_count ?? 0}
                    <div class="card-msg-wrap">
                      <MessageSummaryCard
                        content={msg.content}
                        {expanded}
                        replyCount={msg.side_thread_reply_count ?? 0}
                        openDecisionCount={openDec}
                        resolvedDecisionCount={Math.max(0, totalDec - openDec)}
                        hasSideThread={Boolean(msg.side_thread_id)}
                        onOpenSideThread={() => store.openSideThreadForMessage(msg)}
                        onToggleExpand={() => toggleExpandMsg(msg.id)}
                      />
                      {#if expanded}
                        <!-- svelte-ignore a11y_click_events_have_key_events -->
                        <!-- svelte-ignore a11y_no_static_element_interactions -->
                        <div class="msg-text md-content selectable" onclick={handleMarkdownClick}>
                          {@html renderThreadMarkdown(msg.content, knownBotNames)}
                        </div>
                      {/if}
                    </div>
                  {:else if msg.content}
                    <!-- svelte-ignore a11y_click_events_have_key_events -->
                    <!-- svelte-ignore a11y_no_static_element_interactions -->
                    <div class="msg-text md-content selectable" onclick={handleMarkdownClick}>
                      {@html renderThreadMarkdown(msg.content, knownBotNames)}
                    </div>
                    {#if msg.side_thread_id}
                      {@const replyCount = msg.side_thread_reply_count ?? 0}
                      <button
                        class="side-thread-pill"
                        class:active={store.activeSideThreadId === msg.side_thread_id}
                        onclick={() => store.openSideThreadForMessage(msg)}
                      >
                        <MessageSquare size={12} />
                        <span>
                          {#if replyCount > 0}
                            {replyCount} {replyCount === 1 ? 'reply' : 'replies'} in side thread · Open
                          {:else}
                            Side thread · Open
                          {/if}
                        </span>
                      </button>
                    {/if}
                  {/if}

                  {#if msg.attachments.length > 0}
                    <div class="attachments-wrap">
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
                            <FileText size={15} />
                            <span>{att.original_name}</span>
                          </button>
                        {/if}
                      {/each}
                    </div>
                  {/if}

                  {#if (msg.artifacts?.length ?? 0) > 0}
                    <div class="artifacts-wrap">
                      {#each msg.artifacts ?? [] as art (art.id)}
                        <ArtifactCard artifact={art} />
                      {/each}
                    </div>
                  {/if}

                  {#if msg.reactions.length > 0}
                    <div class="reactions-bar">
                      {#each msg.reactions as r}
                        <button
                          class="reaction-pill"
                          onclick={() => store.toggleThreadReaction(msg.id, r.emoji)}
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

                <!-- Hover toolbar -->
                <div class="row-toolbar">
                  <button
                    class="tb-btn"
                    title="React"
                    onclick={(e) => {
                      e.stopPropagation();
                      const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
                      openMsgMenu(rect.left - 160, rect.bottom + 6, msg);
                    }}
                  >
                    <Smile size={14} />
                  </button>
                  <button
                    class="tb-btn"
                    title="Reply"
                    onclick={() => (store.threadReplyTo = msg)}
                  >
                    <Reply size={14} />
                  </button>
                  <button
                    class="tb-btn"
                    title="Side thread"
                    onclick={() => store.openSideThreadForMessage(msg)}
                  >
                    <GitBranch size={14} />
                  </button>
                  {#if msg.sender_type === 'bot' && !isAcpSwarm}
                    <button
                      class="tb-btn"
                      title="Regenerate"
                      disabled={isStreaming}
                      onclick={() => store.regenerateThreadMessage(msg.id)}
                    >
                      <RefreshCw size={14} />
                    </button>
                  {/if}
                  <button
                    class="tb-btn"
                    title="Edit"
                    onclick={() => startEditMsg(msg)}
                  >
                    <Pencil size={14} />
                  </button>
                  <button
                    class="tb-btn"
                    title="Copy"
                    onclick={() => store.copyText(msg.content, 'Message copied')}
                  >
                    <Copy size={14} />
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
                    <MoreHorizontal size={14} />
                  </button>
                </div>
              </div>
            {/if}
          {/each}

          {#if isAcpSwarm && pendingPermissions.length > 0}
            <div class="acp-perms-stack">
              {#each pendingPermissions as perm (perm.request_id)}
                {@const busy = !!respondingPermIds[perm.request_id]}
                <div class="acp-perm-card" role="alertdialog" aria-label="Permission request">
                  <div class="acp-perm-head">
                    <span class="acp-perm-ico"><ShieldAlert size={15} /></span>
                    <span class="acp-perm-label">Permission Request</span>
                    {#if perm.tool_kind}
                      <span class="acp-perm-kind">{perm.tool_kind}</span>
                    {/if}
                  </div>
                  <div class="acp-perm-title">{perm.tool_title}</div>
                  <div class="acp-perm-actions">
                    {#each perm.options as opt (opt.option_id)}
                      <button
                        type="button"
                        class="acp-perm-btn"
                        class:allow={opt.kind?.toLowerCase().includes('allow')}
                        disabled={busy}
                        onclick={() =>
                          handleAcpPermission(thread.id, perm.request_id, 'selected', opt.option_id)}
                      >
                        {opt.name}
                      </button>
                    {/each}
                    <button
                      type="button"
                      class="acp-perm-btn deny"
                      disabled={busy}
                      onclick={() =>
                        handleAcpPermission(thread.id, perm.request_id, 'cancelled', null)}
                    >
                      Deny
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </div>

      {#if !isNearBottom && visibleMessages.length > 0}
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

      <!-- Pinned Live Working Bots Bar (stays visible even when scrolled up) -->
      {#if isStreaming || workingBots.length > 0}
        <div class="working-banner" role="status" aria-live="polite">
          <div class="working-banner-left">
            <span class="working-banner-status">
              <span class="working-dot" aria-hidden="true"></span>
              <span>
                {#if workingBots.length > 1}
                  {workingBots.length} working
                {:else}
                  Working
                {/if}
              </span>
            </span>

            {#if workingBots.length > 0}
              <div class="working-chips">
                {#each workingBots as wb (wb.id)}
                  <span
                    class="working-bot-chip"
                    title={wb.activity ? `${wb.name}: ${wb.activity}` : `${wb.name} is working`}
                  >
                    <BotAvatar shape={wb.shape} color={wb.color} size={18} animate="think" />
                    <span class="wbc-name">{wb.name}</span>
                    {#if wb.activity && workingBots.length <= 2}
                      <span class="wbc-activity">{wb.activity}</span>
                    {/if}
                  </span>
                {/each}
              </div>
            {:else}
              <span class="working-starting-label">Starting…</span>
            {/if}
          </div>

          <button
            class="stop-stream-pill"
            onclick={() => (isAcpSwarm ? store.cancelAcpTurn(thread.id) : store.stopStreaming(thread.id))}
            title="Stop generating"
          >
            <Square size={10} fill="currentColor" />
            <span>Stop</span>
          </button>
        </div>
      {/if}

      <!-- Bottom Thread Composer -->
      <ThreadComposer />
    </div>

    <!-- Side Thread / Decision Sub-Chat Split Pane -->
    {#if store.activeSideThread || store.activeDecisionThread}
      <SideThreadPane />
    {/if}

    <!-- Slide-in Thread Info Right Drawer -->
    {#if store.threadInfoOpen}
      <aside class="info-drawer">
        <div class="drawer-head">
          <div class="drawer-title">Thread Info</div>
          <button
            class="drawer-close"
            onclick={() => (store.threadInfoOpen = false)}
            aria-label="Close thread info"
          >
            <X size={16} />
          </button>
        </div>

        <div class="drawer-body">
          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Channel & Title</span>
              {#if !editingTitle}
                <button class="edit-link" onclick={() => { titleDraft = thread.title; editingTitle = true; }}>Edit</button>
              {/if}
            </div>
            <div class="info-slug">#{thread.slug}</div>
            {#if editingTitle}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="title-input selectable"
                autofocus
                bind:value={titleDraft}
                placeholder="Thread title..."
                onkeydown={(e) => {
                  if (e.key === 'Enter') saveTitle();
                  if (e.key === 'Escape') {
                    titleDraft = thread.title;
                    editingTitle = false;
                  }
                }}
              />
              <div class="topic-actions">
                <button class="btn-ghost" onclick={() => { titleDraft = thread.title; editingTitle = false; }}>
                  Cancel
                </button>
                <button class="btn-primary" onclick={saveTitle}>Save</button>
              </div>
            {:else}
              <div class="info-title">{thread.title}</div>
            {/if}
          </div>

          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Topic / Goal</span>
              {#if !editingTopic}
                <button class="edit-link" onclick={() => (editingTopic = true)}>Edit</button>
              {/if}
            </div>
            {#if editingTopic}
              <textarea
                class="topic-input selectable"
                rows="3"
                bind:value={topicDraft}
                placeholder="Describe what this thread is trying to accomplish..."
              ></textarea>
              <div class="topic-actions">
                <button class="btn-ghost" onclick={() => { topicDraft = thread.topic; editingTopic = false; }}>
                  Cancel
                </button>
                <button class="btn-primary" onclick={saveTopic}>Save</button>
              </div>
            {:else}
              <p class="info-topic">
                {thread.topic || 'No topic set yet.'}
              </p>
            {/if}
          </div>

          <div class="info-section">
            <div class="info-label">Status</div>
            <div class="status-segmented" role="group" aria-label="Thread status">
              <button
                class="seg-btn"
                class:active={thread.status === 'active'}
                onclick={() => setThreadStatus('active')}
              >
                <CircleDot size={13} />
                <span>Active</span>
              </button>
              <button
                class="seg-btn"
                class:active={thread.status === 'resolved'}
                onclick={() => setThreadStatus('resolved')}
              >
                <CheckCircle2 size={13} />
                <span>Resolved</span>
              </button>
              <button
                class="seg-btn"
                class:active={thread.status === 'archived'}
                onclick={() => setThreadStatus('archived')}
              >
                <Archive size={13} />
                <span>Archived</span>
              </button>
            </div>
          </div>

          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Projects ({thread.projects?.length ?? 0})</span>
              <button class="edit-link" onclick={() => store.openCreateProject()}>New</button>
            </div>
            {#if (thread.projects?.length ?? 0) > 0}
              <div class="drawer-roster">
                {#each thread.projects ?? [] as proj, pIdx (proj.id)}
                  <div class="roster-row">
                    <span class="proj-drawer-ico" style:color={proj.color}><Folder size={16} /></span>
                    <div class="roster-meta">
                      <span class="roster-name">
                        {proj.name}
                        {#if pIdx === 0}
                          <span class="lead-tag">Primary</span>
                        {/if}
                      </span>
                      <span class="roster-sub" title={proj.path}>
                        {proj.path.replace(/^\/Users\/[^/]+/, '~').replace(/^\/home\/[^/]+/, '~')}
                      </span>
                    </div>
                    <button
                      class="pop-icon-btn danger"
                      title="Remove project from thread"
                      onclick={() => store.removeThreadProject(thread.id, proj.id)}
                    >
                      <X size={13} />
                    </button>
                  </div>
                {/each}
              </div>
            {:else}
              <p class="info-topic">No project folders attached yet.</p>
            {/if}

            {#if attachableProjects.length > 0}
              <div class="invite-wrap">
                <div class="invite-lbl">Add project</div>
                <div class="invite-chips">
                  {#each attachableProjects as proj (proj.id)}
                    <button
                      class="invite-chip"
                      title={proj.path}
                      onclick={() => store.addThreadProject(thread.id, proj.id)}
                    >
                      <span style:color={proj.color} style="display:inline-flex"><Folder size={12} /></span>
                      <span>{proj.name}</span>
                      <Plus size={12} />
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
          </div>

          <div class="info-section">
            <div class="info-label-row">
              <span class="info-label">Artifacts ({store.artifacts.length})</span>
              <button
                type="button"
                class="edit-link"
                onclick={() => {
                  store.viewerLauncherOpen = true;
                  store.viewerOpen = true;
                }}
              >
                Browse Files
              </button>
            </div>
            {#if store.artifacts.length > 0}
              <div class="drawer-roster">
                {#each store.artifacts as art (art.id)}
                  <button
                    type="button"
                    class="roster-row artifact-drawer-row"
                    onclick={() => store.openArtifactInViewer(art)}
                  >
                    <span class="proj-drawer-ico">
                      {#if art.kind === 'website'}
                        <Globe size={15} />
                      {:else}
                        <FileText size={15} />
                      {/if}
                    </span>
                    <div class="roster-meta">
                      <span class="roster-name">{art.title}</span>
                      <span class="roster-sub">{art.kind}</span>
                    </div>
                  </button>
                {/each}
              </div>
            {:else}
              <p class="info-topic">No artifacts yet. Open the Viewer to preview websites, specs, or workspace files.</p>
            {/if}
          </div>

          <div class="info-section">
            <div class="info-label">Participants ({thread.participants.length})</div>
            <div class="drawer-roster">
              {#each thread.participants as p (p.bot_id)}
                {@const rBadge = getBotModelBadge(p.bot_id, p.provider)}
                {@const rWorking = workingBotIdSet.has(p.bot_id)}
                <div class="roster-row" class:is-working={rWorking}>
                  <BotAvatar
                    shape={p.shape}
                    color={p.color}
                    size={26}
                    animate={rWorking ? 'think' : 'none'}
                  />
                  <div class="roster-meta">
                    <span class="roster-name">
                      {p.name}
                      {#if rWorking}
                        <span class="working-pill">
                          <span class="working-dot" aria-hidden="true"></span>
                          <span>Working</span>
                        </span>
                      {/if}
                    </span>
                    {#if rBadge}
                      <span class="roster-sub">{rBadge.label}</span>
                    {/if}
                  </div>
                  {#if thread.participants.length > 1}
                    <button
                      class="pop-icon-btn danger"
                      title="Remove from thread"
                      onclick={() => store.removeThreadParticipant(thread.id, p.bot_id)}
                    >
                      <UserMinus size={13} />
                    </button>
                  {/if}
                </div>
              {/each}
            </div>

            {#if invitableTeams.length > 0}
              <div class="invite-wrap">
                <div class="invite-lbl">Add a team</div>
                <div class="invite-chips">
                  {#each invitableTeams as team (team.id)}
                    {@const remaining = team.members.filter((m) => !participantIdSet.has(m.bot_id)).length}
                    <button
                      class="invite-chip"
                      onclick={() => store.addTeamToThread(thread.id, team)}
                    >
                      <span class="pop-team-dot" style:background={team.color}></span>
                      <span>{team.name}</span>
                      <span class="chip-rem">+{remaining}</span>
                      <Plus size={12} />
                    </button>
                  {/each}
                </div>
              </div>
            {/if}

            {#if invitableBots.length > 0}
              <div class="invite-wrap">
                <div class="invite-lbl">Add to thread</div>
                <div class="invite-chips">
                  {#each invitableBots as b (b.id)}
                    <button
                      class="invite-chip"
                      onclick={() => store.addThreadParticipant(thread.id, b.id)}
                    >
                      <BotAvatar shape={b.shape} color={b.color} size={16} />
                      <span>{b.name}</span>
                      <Plus size={12} />
                    </button>
                  {/each}
                </div>
              </div>
            {/if}
          </div>

          <div class="info-section actions-sec">
            <button
              class="drawer-action-btn primary"
              disabled={store.summarizingThread}
              onclick={() => store.summarizeActiveThread()}
            >
              <Sparkles size={15} />
              <span>
                {store.summarizingThread ? 'Summarizing thread…' : 'Ask Chief of Staff to summarize'}
              </span>
            </button>

            {#if store.chiefOfStaffBot}
              {@const cos = store.chiefOfStaffBot}
              <button
                class="drawer-action-btn"
                onclick={() => store.selectBot(cos.id)}
              >
                <Crown size={15} />
                <span>Back to Chief of Staff</span>
                <ArrowUpRight size={14} class="ml-auto" />
              </button>
            {/if}
          </div>
        </div>
      </aside>
    {/if}
  {:else}
    <div class="empty-thread">
      <p>Select a thread from the sidebar or start a new one.</p>
    </div>
  {/if}
</section>

<!-- Thread Message Context Menu -->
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
      {#each quickEmojis as em}
        <button
          class="emoji-btn"
          onclick={() => {
            const target = m;
            msgMenu = null;
            store.toggleThreadReaction(target.id, em);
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
        store.threadReplyTo = target;
      }}
    >
      <Reply size={14} />
      <span>Reply</span>
    </button>
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.openSideThreadForMessage(target);
      }}
    >
      <GitBranch size={14} />
      <span>{m.side_thread_id ? 'Open side thread' : 'Start side thread'}</span>
    </button>
    {#if m.sender_type === 'bot'}
      <button
        class="ctx-item"
        disabled={isStreaming}
        onclick={() => {
          const target = m;
          msgMenu = null;
          store.regenerateThreadMessage(target.id);
        }}
      >
        <RefreshCw size={14} />
        <span>Regenerate</span>
      </button>
    {/if}
    <button
      class="ctx-item"
      onclick={() => startEditMsg(m)}
    >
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
    <button
      class="ctx-item"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.copyText(target.request_id, 'Request ID copied');
      }}
    >
      <Copy size={14} />
      <span>Copy request ID</span>
    </button>
    <div class="ctx-div"></div>
    <button
      class="ctx-item danger"
      onclick={() => {
        const target = m;
        msgMenu = null;
        store.deleteThreadMessage(target.id);
      }}
    >
      <Trash2 size={14} />
      <span>Delete</span>
    </button>
  </div>
{/if}

<style>
  .thread-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    background: var(--bg-chat);
    overflow: hidden;
  }

  .thread-main {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    position: relative;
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

  .thread-header {
    min-height: 58px;
    padding: 10px 16px 10px 20px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    background: rgba(18, 18, 18, 0.94);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 14px;
    flex-shrink: 0;
    -webkit-app-region: drag;
  }

  .header-left {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 2px;
    -webkit-app-region: no-drag;
  }

  .slug-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }

  .hash-badge {
    width: 24px;
    height: 24px;
    border-radius: 7px;
    background: rgba(255, 255, 255, 0.06);
    color: #d4d4d8;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .thread-slug {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .thread-title-sep {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .thread-title {
    font-size: 13.5px;
    color: var(--text-secondary);
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .thread-topic-line {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    padding-left: 30px;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    -webkit-app-region: no-drag;
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    background: rgba(52, 199, 89, 0.12);
    border: 1px solid rgba(52, 199, 89, 0.28);
    color: #5ce07f;
    transition: background 0.12s ease;
  }

  .status-pill:hover {
    background: rgba(52, 199, 89, 0.2);
  }

  .status-pill.resolved {
    background: rgba(255, 255, 255, 0.06);
    border-color: rgba(255, 255, 255, 0.12);
    color: var(--text-secondary);
  }

  .part-anchor {
    position: relative;
  }

  .participants-btn {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 10px 0 6px;
    border-radius: 999px;
    background: #1f1f22;
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
  }

  .participants-btn:hover {
    background: #29292d;
  }

  .avatar-stack {
    display: flex;
    align-items: center;
  }

  .stack-item {
    display: inline-flex;
    margin-left: -6px;
  }

  .stack-item:first-child {
    margin-left: 0;
  }

  .part-count {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .participants-popover {
    position: absolute;
    top: 38px;
    right: 0;
    width: 270px;
    background: #1d1d20;
    border: 1px solid rgba(255, 255, 255, 0.11);
    border-radius: 14px;
    padding: 10px;
    box-shadow: 0 18px 44px rgba(0, 0, 0, 0.65);
    z-index: 60;
    animation: fade-in 0.1s ease-out;
  }

  .pop-title {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-strong);
    padding: 2px 4px 8px;
  }

  .pop-subtitle {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-muted);
    padding: 2px 4px 6px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .pop-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .pop-row,
  .pop-add-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 7px;
    border-radius: 9px;
    width: 100%;
    text-align: left;
  }

  .pop-add-row:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .pop-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .pop-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .lead-tag {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(246, 148, 18, 0.18);
    color: #ffbd59;
  }

  .pop-sub {
    font-size: 11px;
    color: var(--text-muted);
  }

  .pop-icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .pop-icon-btn.danger:hover {
    background: rgba(240, 77, 88, 0.16);
    color: #f04d58;
  }

  .add-plus {
    margin-left: auto;
    color: #7cc0ff;
    display: flex;
  }

  .pop-team-dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    flex-shrink: 0;
  }

  .pop-team-rem,
  .chip-rem {
    font-size: 11px;
    color: var(--text-muted);
    font-weight: 500;
  }

  .pop-divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.08);
    margin: 8px 2px;
  }

  .hdr-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    background: #1f1f22;
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: #e4e4e7;
    font-size: 12.5px;
    font-weight: 500;
    transition: background 0.12s ease;
  }

  .hdr-btn:hover:not(:disabled) {
    background: #2b2b2f;
    color: #ffffff;
  }

  .hdr-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .hdr-icon-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .hdr-icon-btn:hover,
  .hdr-icon-btn.active {
    background: rgba(255, 255, 255, 0.09);
    color: #ffffff;
  }

  .thread-scroll {
    flex: 1;
    overflow-y: auto;
    padding: 16px 0 16px;
  }

  .thread-stream {
    max-width: 880px;
    margin: 0 auto;
    padding: 0 20px;
    display: flex;
    flex-direction: column;
  }

  .empty-thread {
    padding: 64px 24px;
    text-align: center;
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .empty-hash {
    width: 48px;
    height: 48px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.06);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-strong);
    margin-bottom: 4px;
  }

  .empty-thread h3 {
    margin: 0;
    font-size: 17px;
    color: var(--text-strong);
  }

  .empty-thread p {
    margin: 0;
    max-width: 420px;
    font-size: 13.5px;
  }

  .day-divider {
    display: flex;
    align-items: center;
    justify-content: center;
    margin: 14px 0 10px;
    position: relative;
  }

  .day-divider::before {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    height: 1px;
    background: rgba(255, 255, 255, 0.06);
  }

  .day-divider span {
    position: relative;
    background: var(--bg-chat);
    padding: 2px 12px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    font-size: 11px;
    color: var(--text-secondary);
  }

  .system-row {
    display: flex;
    justify-content: center;
    margin: 8px 0;
  }

  .system-pill {
    font-size: 12px;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.06);
    padding: 3px 12px;
    border-radius: 999px;
  }

  .slack-row {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding: 7px 10px;
    border-radius: 10px;
    position: relative;
    transition: background 0.08s ease;
  }

  .slack-row.compact {
    padding-top: 2px;
    padding-bottom: 2px;
  }

  .slack-row:hover {
    background: rgba(255, 255, 255, 0.032);
  }

  .gutter {
    width: 38px;
    flex-shrink: 0;
    display: flex;
    justify-content: center;
    padding-top: 2px;
  }

  .user-av {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    background: #232328;
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: #e4e4e7;
    font-size: 12.5px;
    font-weight: 600;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .hover-time {
    font-size: 10px;
    color: var(--text-muted);
    opacity: 0;
    padding-top: 4px;
    white-space: nowrap;
  }

  .slack-row:hover .hover-time {
    opacity: 1;
  }

  .body-col {
    flex: 1;
    min-width: 0;
  }

  .speaker-line {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-bottom: 2px;
    flex-wrap: wrap;
  }

  .speaker-name {
    font-size: 14px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .engine-badge {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.07);
    color: #c4c4cc;
    white-space: nowrap;
  }

  .engine-badge[data-kind='anthropic'],
  .engine-badge[data-kind='claude'] {
    background: rgba(249, 103, 14, 0.16);
    color: #ff9c5b;
  }

  .engine-badge[data-kind='openai'] {
    background: rgba(20, 195, 112, 0.16);
    color: #5ce09e;
  }

  .engine-badge[data-kind='xai'] {
    background: rgba(144, 90, 251, 0.18);
    color: #b996ff;
  }

  .engine-badge[data-kind='ollama'] {
    background: rgba(19, 184, 163, 0.16);
    color: #5eead4;
  }

  .engine-badge[data-kind='agy'] {
    background: rgba(24, 132, 252, 0.16);
    color: #7cc0ff;
  }

  .engine-badge[data-kind='pi'] {
    background: rgba(16, 185, 129, 0.18);
    color: #6ee7b7;
  }

  .msg-time {
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .reply-quote {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-secondary);
    margin-bottom: 4px;
    max-width: 520px;
  }

  .rq-bar {
    width: 2px;
    height: 13px;
    border-radius: 2px;
    background: rgba(255, 255, 255, 0.26);
    flex-shrink: 0;
  }

  .rq-author {
    font-weight: 600;
    color: #c4c4cc;
    flex-shrink: 0;
  }

  .rq-snippet {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .msg-text {
    font-size: 14.2px;
    line-height: 1.5;
    color: #eaeaea;
    word-break: break-word;
  }

  .attachments-wrap {
    margin-top: 8px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .img-card {
    border-radius: 12px;
    overflow: hidden;
    max-width: 320px;
    border: 1px solid rgba(255, 255, 255, 0.08);
  }

  .img-card img {
    display: block;
    max-height: 220px;
    width: auto;
    object-fit: cover;
  }

  .file-card {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 7px 11px;
    border-radius: 10px;
    background: #1f1f22;
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-primary);
    text-decoration: none;
    font-size: 12.5px;
  }

  .reactions-bar {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 6px;
  }

  .reaction-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    border-radius: 999px;
    background: #222226;
    border: 1px solid rgba(255, 255, 255, 0.09);
    font-size: 12.5px;
  }

  .reaction-pill:hover {
    background: #2c2c32;
  }

  .r-count {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .row-toolbar {
    position: absolute;
    top: -10px;
    right: 10px;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 2px;
    border-radius: 9px;
    background: #1f1f22;
    border: 1px solid rgba(255, 255, 255, 0.1);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.45);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.1s ease;
  }

  .slack-row:hover .row-toolbar {
    opacity: 1;
    pointer-events: auto;
  }

  .tb-btn {
    width: 26px;
    height: 26px;
    border-radius: 6px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .tb-btn:hover {
    background: rgba(255, 255, 255, 0.09);
    color: #ffffff;
  }

  /* Thread Info Right Drawer */
  .info-drawer {
    width: 304px;
    min-width: 304px;
    height: 100%;
    background: #111113;
    border-left: 1px solid rgba(255, 255, 255, 0.07);
    display: flex;
    flex-direction: column;
    animation: fade-in 0.12s ease-out;
  }

  .drawer-head {
    height: 58px;
    padding: 0 14px 0 18px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.07);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .drawer-title {
    font-size: 14.5px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .drawer-close {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    color: var(--text-secondary);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .drawer-close:hover {
    background: rgba(255, 255, 255, 0.08);
    color: #fff;
  }

  .drawer-body {
    flex: 1;
    overflow-y: auto;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .info-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .info-label-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .info-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-muted);
  }

  .edit-link {
    font-size: 12px;
    color: #7cc0ff;
  }

  .edit-link:hover {
    text-decoration: underline;
  }

  .info-slug {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .info-title {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .info-topic {
    margin: 0;
    font-size: 13px;
    color: #d4d4d8;
    line-height: 1.45;
  }

  .topic-input {
    width: 100%;
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13px;
    color: #ffffff;
    resize: vertical;
    outline: none;
  }

  .topic-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }

  .btn-ghost {
    padding: 5px 10px;
    border-radius: 8px;
    font-size: 12px;
    color: var(--text-secondary);
    background: rgba(255, 255, 255, 0.06);
  }

  .btn-primary {
    padding: 5px 12px;
    border-radius: 8px;
    font-size: 12px;
    font-weight: 500;
    background: #4d9bff;
    color: #0b0b0c;
  }

  .title-input {
    width: 100%;
    height: 34px;
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 9px;
    padding: 0 10px;
    font-size: 13px;
    color: #ffffff;
    outline: none;
  }

  .status-segmented {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 5px;
  }

  .seg-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 4px;
    height: 32px;
    padding: 0 6px;
    border-radius: 8px;
    font-size: 11.5px;
    font-weight: 500;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid rgba(255, 255, 255, 0.08);
    color: var(--text-secondary);
    transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
  }

  .seg-btn:hover {
    background: rgba(255, 255, 255, 0.09);
    color: var(--text-strong);
  }

  .seg-btn.active {
    background: rgba(24, 132, 252, 0.18);
    border-color: rgba(24, 132, 252, 0.42);
    color: #7cc0ff;
  }

  .status-anchor {
    position: relative;
  }

  .status-pill.archived {
    background: rgba(255, 255, 255, 0.06);
    border-color: rgba(255, 255, 255, 0.12);
    color: var(--text-muted);
  }

  .status-dropdown {
    position: absolute;
    top: 36px;
    right: 0;
    width: 152px;
    background: #1d1d20;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 12px;
    padding: 5px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    z-index: 60;
    animation: fade-in 0.1s ease-out;
  }

  .status-opt {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px;
    border-radius: 8px;
    font-size: 12.5px;
    color: var(--text-primary);
    text-align: left;
  }

  .status-opt:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .status-opt.selected {
    background: rgba(24, 132, 252, 0.18);
    color: #7cc0ff;
    font-weight: 500;
  }

  .slack-row.msg-highlight {
    background: rgba(24, 132, 252, 0.14);
    box-shadow: 0 0 0 2px rgba(24, 132, 252, 0.4);
  }

  .inline-edit-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 4px;
  }

  .inline-edit-textarea {
    width: 100%;
    background: #1a1a1d;
    border: 1px solid rgba(255, 255, 255, 0.18);
    border-radius: 10px;
    padding: 8px 10px;
    font-size: 13.5px;
    line-height: 1.45;
    color: #ffffff;
    resize: vertical;
    outline: none;
  }

  .inline-edit-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .stop-stream-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 9px;
    border-radius: 999px;
    background: rgba(240, 77, 88, 0.16);
    border: 1px solid rgba(240, 77, 88, 0.34);
    color: #ff6b75;
    font-size: 11.5px;
    font-weight: 500;
    margin-left: 6px;
    transition: background 0.12s ease;
  }

  .stop-stream-pill:hover {
    background: rgba(240, 77, 88, 0.26);
    color: #ff8a92;
  }

  .scroll-bottom-btn {
    position: absolute;
    bottom: 92px;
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

  .ctx-item.danger {
    color: #f04d58;
  }

  .ctx-item.danger:hover {
    background: rgba(240, 77, 88, 0.12);
  }

  .drawer-roster {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .roster-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 5px 6px;
    border-radius: 9px;
    background: rgba(255, 255, 255, 0.03);
  }

  .roster-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .roster-name {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
  }

  .roster-sub {
    font-size: 11px;
    color: var(--text-muted);
  }

  .invite-wrap {
    margin-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .invite-lbl {
    font-size: 11px;
    color: var(--text-muted);
  }

  .invite-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .invite-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.05);
    border: 1px solid rgba(255, 255, 255, 0.09);
    font-size: 12px;
    color: var(--text-primary);
  }

  .invite-chip:hover {
    background: rgba(255, 255, 255, 0.1);
  }

  .actions-sec {
    gap: 8px;
    padding-top: 6px;
    border-top: 1px solid rgba(255, 255, 255, 0.07);
  }

  .drawer-action-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border-radius: 10px;
    font-size: 13px;
    font-weight: 500;
    background: #1d1d20;
    border: 1px solid rgba(255, 255, 255, 0.09);
    color: var(--text-primary);
    text-align: left;
  }

  .drawer-action-btn:hover:not(:disabled) {
    background: #27272c;
    color: #fff;
  }

  .drawer-action-btn.primary {
    background: rgba(246, 148, 18, 0.14);
    border-color: rgba(246, 148, 18, 0.28);
    color: #ffbd59;
  }

  .drawer-action-btn.primary:hover:not(:disabled) {
    background: rgba(246, 148, 18, 0.22);
  }

  /* Context menu */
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

  /* Side Threads Header & Popover */
  .slug-row-btn {
    background: transparent;
    border: none;
    padding: 2px 6px 2px 0;
    border-radius: 8px;
    cursor: pointer;
    text-align: left;
    max-width: 100%;
    transition: background 0.12s ease;
  }

  .slug-row-btn:hover {
    background: var(--bg-surface);
  }

  .slug-row-btn :global(.slug-caret) {
    color: var(--text-muted);
    flex-shrink: 0;
    opacity: 0.7;
  }

  .side-threads-anchor {
    position: relative;
  }

  .side-threads-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .st-count-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11px;
    font-weight: 600;
  }

  .side-threads-popover {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    width: 320px;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    border-radius: 14px;
    padding: 10px;
    box-shadow: 0 18px 46px rgba(0, 0, 0, 0.32);
    z-index: 90;
    display: flex;
    flex-direction: column;
    gap: 8px;
    animation: fade-in 0.1s ease-out;
  }

  .st-pop-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .st-pop-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .st-new-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 4px 8px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent-color);
    font-size: 11.5px;
    font-weight: 600;
  }

  .st-new-btn:hover {
    filter: brightness(1.08);
  }

  .st-create-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-radius: 10px;
    background: var(--bg-chat);
    border: 1px solid var(--border-subtle);
  }

  .st-input {
    width: 100%;
    background: var(--bg-composer);
    border: 1px solid var(--border-medium);
    border-radius: 7px;
    padding: 6px 9px;
    font-size: 12.5px;
    color: var(--text-strong);
    outline: none;
  }

  .st-input:focus {
    border-color: var(--accent-color);
  }

  .st-form-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
  }

  .st-empty {
    font-size: 12.5px;
    color: var(--text-muted);
    padding: 12px 6px;
    text-align: center;
    line-height: 1.45;
  }

  .st-list {
    display: flex;
    flex-direction: column;
    gap: 3px;
    max-height: 260px;
    overflow-y: auto;
  }

  .st-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 9px;
    border-radius: 9px;
    text-align: left;
    color: var(--text-primary);
  }

  .st-row:hover {
    background: var(--bg-surface-hover);
  }

  .st-row.active {
    background: var(--accent-soft);
    color: var(--text-strong);
  }

  .st-row-body {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .st-row-title {
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .st-row-sub {
    font-size: 11.5px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .st-row-count {
    font-size: 11px;
    font-weight: 600;
    color: var(--text-secondary);
    background: var(--bg-surface-hover);
    padding: 2px 7px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  /* Decision Chip */
  .decision-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin: 2px 0 6px;
    padding: 3px 9px;
    border-radius: 999px;
    background: rgba(16, 185, 129, 0.13);
    border: 1px solid rgba(16, 185, 129, 0.3);
    color: #34d399;
    font-size: 11.5px;
    font-weight: 600;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  :global(:root[data-theme="light"]) .decision-chip {
    color: #047857;
  }

  .decision-chip:hover {
    background: rgba(16, 185, 129, 0.22);
    border-color: rgba(16, 185, 129, 0.45);
  }

  /* Decisions Header Pill & Pinned Panel */
  .decisions-hdr-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .decisions-hdr-pill.has-open {
    border-color: rgba(245, 158, 11, 0.35);
  }

  .decisions-hdr-pill.all-done {
    border-color: rgba(34, 197, 94, 0.35);
  }

  .dec-pill-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 5px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--text-strong);
    font-size: 11px;
    font-weight: 600;
  }

  .decisions-pin-wrap {
    padding: 10px 20px 6px;
    border-bottom: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    flex-shrink: 0;
  }

  .card-msg-wrap {
    margin-top: 4px;
  }

  .system-card-row {
    padding: 6px 0;
    border-radius: 12px;
  }

  /* Decision Resolved Green-Tick Card */
  .decision-resolved-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 11px 13px;
    border-radius: 12px;
    background: rgba(34, 197, 94, 0.08);
    border: 1px solid rgba(34, 197, 94, 0.3);
    color: var(--text-primary);
  }

  .drc-head {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .drc-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .drc-label {
    font-size: 11px;
    font-weight: 600;
    color: #22c55e;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .drc-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--text-strong);
  }

  .drc-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.46;
    color: var(--text-primary);
  }

  .drc-footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 6px;
    border-top: 1px solid rgba(34, 197, 94, 0.2);
  }

  .drc-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 9px;
    border-radius: 7px;
    border: 1px solid rgba(34, 197, 94, 0.35);
    background: rgba(34, 197, 94, 0.12);
    color: #22c55e;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    transition: background-color 0.14s ease, border-color 0.14s ease;
  }

  .drc-btn:hover {
    background: rgba(34, 197, 94, 0.2);
    border-color: #22c55e;
  }

  /* Short Message Side Thread Pill */
  .side-thread-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 6px;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-color);
    font-size: 12px;
    font-weight: 500;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .side-thread-pill:hover,
  .side-thread-pill.active {
    border-color: var(--accent-color);
    filter: brightness(1.06);
  }

  /* Antigravity ACP Swarm header pill, stop button & permission cards */
  .acp-swarm-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    background: rgba(168, 85, 247, 0.14);
    border: 1px solid rgba(168, 85, 247, 0.34);
    color: #c084fc;
  }

  .acp-session-badge {
    font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 999px;
    background: rgba(168, 85, 247, 0.18);
    color: #e9d5ff;
  }

  .stop-swarm-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    background: rgba(239, 68, 68, 0.14);
    border: 1px solid rgba(239, 68, 68, 0.38);
    color: #f87171;
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .stop-swarm-btn:hover {
    background: rgba(239, 68, 68, 0.24);
    border-color: rgba(239, 68, 68, 0.6);
    color: #fca5a5;
  }

  .acp-perms-stack {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin: 12px 0 6px;
  }

  .acp-perm-card {
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 12px 14px;
    border-radius: 12px;
    background: rgba(245, 158, 11, 0.08);
    border: 1px solid rgba(245, 158, 11, 0.34);
    color: var(--text-primary);
  }

  .acp-perm-head {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .acp-perm-ico {
    display: inline-flex;
    align-items: center;
    color: #f59e0b;
    flex-shrink: 0;
  }

  .acp-perm-label {
    font-size: 11px;
    font-weight: 600;
    color: #f59e0b;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .acp-perm-kind {
    font-size: 11px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.07);
    color: var(--text-secondary);
  }

  .acp-perm-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-strong);
    line-height: 1.4;
    word-break: break-word;
  }

  .acp-perm-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
    padding-top: 4px;
  }

  .acp-perm-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 30px;
    padding: 0 12px;
    border-radius: 8px;
    font-size: 12.5px;
    font-weight: 500;
    background: var(--bg-surface);
    border: 1px solid var(--border-medium);
    color: var(--text-primary);
    transition: background 0.12s ease, border-color 0.12s ease;
  }

  .acp-perm-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .acp-perm-btn.allow {
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.4);
    color: #4ade80;
    font-weight: 600;
  }

  .acp-perm-btn.allow:hover:not(:disabled) {
    background: rgba(34, 197, 94, 0.24);
    border-color: #22c55e;
  }

  .acp-perm-btn.deny {
    background: rgba(239, 68, 68, 0.12);
    border-color: rgba(239, 68, 68, 0.34);
    color: #f87171;
  }

  .acp-perm-btn.deny:hover:not(:disabled) {
    background: rgba(239, 68, 68, 0.22);
    border-color: rgba(239, 68, 68, 0.58);
  }

  .acp-perm-btn:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .working-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 18px;
    background: var(--bg-surface);
    border-top: 1px solid rgba(245, 158, 11, 0.28);
    flex-shrink: 0;
  }

  .working-banner-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    flex: 1;
    flex-wrap: wrap;
  }

  .working-banner-status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: #f59e0b;
    white-space: nowrap;
    flex-shrink: 0;
  }

  .working-chips {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .working-bot-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px 3px 5px;
    border-radius: 999px;
    background: var(--bg-composer);
    border: 1px solid rgba(245, 158, 11, 0.3);
    max-width: 340px;
    min-width: 0;
  }

  .wbc-name {
    font-size: 12px;
    font-weight: 600;
    color: var(--text-strong);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .wbc-activity {
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }

  .working-starting-label {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .working-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #f59e0b;
    flex-shrink: 0;
    animation: working-pulse 1.3s ease-in-out infinite;
  }

  .working-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-left: 5px;
    padding: 1px 6px;
    border-radius: 999px;
    font-size: 10.5px;
    font-weight: 600;
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    border: 1px solid rgba(245, 158, 11, 0.3);
    vertical-align: middle;
  }

  .participants-btn.has-working {
    border-color: rgba(245, 158, 11, 0.42);
  }

  .stack-item.is-working {
    position: relative;
    border-radius: 50%;
    box-shadow: 0 0 0 2px rgba(245, 158, 11, 0.72);
    z-index: 2;
  }

  @keyframes working-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.4;
      transform: scale(0.78);
    }
  }

  .project-hdr-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 9px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: 11.5px;
    font-weight: 500;
    max-width: 150px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .project-hdr-pill:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
  }

  .project-hdr-ico,
  .proj-drawer-ico {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .viewer-hdr-badge {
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

  .artifacts-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 6px;
  }

  .artifact-drawer-row {
    width: 100%;
    text-align: left;
    cursor: pointer;
    border-radius: 8px;
    padding: 6px 8px;
  }

  .artifact-drawer-row:hover {
    background: var(--bg-surface-hover);
  }
</style>
