<script lang="ts">
  import {
    Check,
    ChevronRight,
    Layers,
    MessageSquare,
    RefreshCw,
    AtSign,
    UserCheck,
    Bell,
    ExternalLink,
    Hash
  } from 'lucide-svelte';
  import BotAvatar from './BotAvatar.svelte';
  import LinearStatusIcon from './LinearStatusIcon.svelte';
  import { store } from '../stores/app.svelte';
  import {
    formatClockTime,
    handleMarkdownClickEvent,
    renderThreadMarkdown,
    stripAcpActivityMarkers
  } from '../markdown';
  import type { ActionCardItem, LinearNotification } from '../types';

  type InboxTab = 'all' | 'linear' | 'harness';
  let activeTab = $state<InboxTab>('all');

  const knownBotNames = $derived(store.bots.map((b) => b.name));
  const openDecisions = $derived(store.openGlobalActionCards);
  const recentCards = $derived(
    store.globalActionCards.filter((c) => {
      if (c.kind === 'decision' && !c.resolved) return false;
      if (c.kind === 'status' && c.status !== 'blocked' && c.status !== 'failed') return false;
      return true;
    })
  );
  const linearNotifications = $derived(store.linearNotifications);
  const unreadLinearCount = $derived(store.unreadLinearNotifications.length);

  const showLinearSection = $derived(
    store.linearConnected && (activeTab === 'all' || activeTab === 'linear')
  );
  const showHarnessSection = $derived(activeTab === 'all' || activeTab === 'harness');

  const isEmpty = $derived.by(() => {
    const hasLinear = showLinearSection && linearNotifications.length > 0;
    const hasHarness =
      showHarnessSection && (openDecisions.length > 0 || recentCards.length > 0);
    return !hasLinear && !hasHarness;
  });

  function openCard(item: ActionCardItem, navMode: 'actions' | 'all') {
    if (item.kind === 'decision' && item.decision_id) {
      void store.openCardFocus({
        kind: 'decision',
        id: item.decision_id,
        threadId: item.thread_id,
        scope: 'global',
        returnView: 'action_cards',
        navMode
      });
    } else if (item.message_id) {
      void store.openCardFocus({
        kind: 'message',
        id: item.message_id,
        threadId: item.thread_id,
        scope: 'global',
        returnView: 'action_cards',
        navMode,
        sideThreadId: item.side_thread_id
      });
    }
  }

  function openExternalLink(url: string) {
    if (window.clankers?.openExternal) {
      void window.clankers.openExternal(url);
    } else {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

  function findLinkedChat(issueId?: string | null) {
    if (!issueId) return null;
    return (
      store.threads.find(
        (t) => !t.parent_thread_id && t.status !== 'archived' && t.linear_issue_id === issueId
      ) ?? null
    );
  }

  function openNotification(n: LinearNotification) {
    if (!n.read_at) {
      void store.markLinearNotificationRead(n.id);
    }
    const orgKey = store.linearWorkspace?.organization?.url_key;
    const targetUrl =
      n.issue_url ||
      (orgKey && n.issue_identifier
        ? `https://linear.app/${encodeURIComponent(orgKey)}/issue/${encodeURIComponent(n.issue_identifier)}`
        : null);
    if (targetUrl) {
      openExternalLink(targetUrl);
    }
  }

  function notificationActionText(n: LinearNotification): string {
    const raw = (n.type || n.notification_type || '').toLowerCase();
    if (raw.includes('mention')) return 'mentioned you';
    if (raw.includes('reply') || raw.includes('comment')) return 'commented';
    if (raw.includes('assign')) return 'assigned you';
    if (raw.includes('reaction')) return 'reacted';
    if (raw.includes('status') || raw.includes('state')) return 'updated status';
    if (raw.includes('priority')) return 'updated priority';
    if (raw.includes('sub')) return 'updated sub-issue';
    return raw ? raw.replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase() : 'updated';
  }

  function notificationKind(n: LinearNotification): 'mention' | 'assign' | 'comment' | 'other' {
    const raw = (n.type || n.notification_type || '').toLowerCase();
    if (raw.includes('mention')) return 'mention';
    if (raw.includes('assign')) return 'assign';
    if (raw.includes('comment') || raw.includes('reply')) return 'comment';
    return 'other';
  }

  function formatRelativeTime(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return '';
    const diffSec = Math.floor((Date.now() - d.getTime()) / 1000);
    if (diffSec < 60) return 'now';
    const diffMin = Math.floor(diffSec / 60);
    if (diffMin < 60) return `${diffMin}m`;
    const diffHr = Math.floor(diffMin / 60);
    if (diffHr < 24) return `${diffHr}h`;
    const diffDays = Math.floor(diffHr / 24);
    if (diffDays < 7) return `${diffDays}d`;
    return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });
  }

  function cleanSnippet(body?: string | null): string {
    if (!body) return '';
    const users = store.linearWorkspace?.users ?? [];
    let text = body.replace(
      /https:\/\/linear\.app\/[^\s)]+\/profiles\/([^\s/?#)]+)/gi,
      (full, rawHandle: string) => {
        const matched = users.find(
          (u) =>
            (u.url && u.url.toLowerCase() === full.toLowerCase()) ||
            u.display_name.toLowerCase() === decodeURIComponent(rawHandle).toLowerCase()
        );
        return `@${matched?.display_name || matched?.name || decodeURIComponent(rawHandle)}`;
      }
    );
    text = text.replace(/\s+/g, ' ').trim();
    return text.length > 160 ? `${text.slice(0, 157)}…` : text;
  }

  function actorInitials(name?: string | null): string {
    const clean = (name || '?').trim();
    const parts = clean.split(/\s+/);
    if (parts.length >= 2) return `${parts[0][0] ?? ''}${parts[1][0] ?? ''}`.toUpperCase();
    return clean.slice(0, 2).toUpperCase();
  }

  function refreshInbox() {
    void store.refreshGlobalActivity();
    if (store.linearConnected) {
      void store.refreshLinearNotifications();
    }
  }

  function handleCardMarkdownClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest('a, .code-copy-btn')) {
      e.stopPropagation();
      handleMarkdownClickEvent(e, {
        onCopyCode: (code) => store.copyText(code, 'Code copied'),
        onOpenUrl: (href, openExternal) => {
          if (openExternal) void store.openExternalUrl(href);
          else store.openUrlInViewer(href);
        }
      });
    }
  }
</script>

<section class="global-cards-shell" aria-label="Inbox">
  <!-- 40px flat Linear Inbox Header -->
  <header class="gc-hdr">
    <div class="gc-hdr-left">
      <h1 class="hdr-title">Inbox</h1>

      <div class="inbox-pills" role="tablist" aria-label="Inbox filter">
        <button
          type="button"
          role="tab"
          class="inbox-pill"
          class:selected={activeTab === 'all'}
          aria-selected={activeTab === 'all'}
          onclick={() => (activeTab = 'all')}
        >
          <span>All</span>
          {#if openDecisions.length + unreadLinearCount > 0}
            <span class="pill-count">{openDecisions.length + unreadLinearCount}</span>
          {/if}
        </button>

        {#if store.linearConnected}
          <button
            type="button"
            role="tab"
            class="inbox-pill"
            class:selected={activeTab === 'linear'}
            aria-selected={activeTab === 'linear'}
            onclick={() => (activeTab = 'linear')}
          >
            <span>Linear</span>
            {#if unreadLinearCount > 0}
              <span class="pill-count is-indigo">{unreadLinearCount}</span>
            {/if}
          </button>
        {/if}

        <button
          type="button"
          role="tab"
          class="inbox-pill"
          class:selected={activeTab === 'harness'}
          aria-selected={activeTab === 'harness'}
          onclick={() => (activeTab = 'harness')}
        >
          <span>Swarm</span>
          {#if openDecisions.length > 0}
            <span class="pill-count is-warn">{openDecisions.length}</span>
          {/if}
        </button>
      </div>
    </div>

    <div class="gc-hdr-right">
      <button
        type="button"
        class="refresh-icon-btn"
        onclick={refreshInbox}
        disabled={store.linearNotificationsLoading}
        title="Sync Inbox"
        aria-label="Refresh Inbox"
      >
        <RefreshCw size={12.5} class={store.linearNotificationsLoading ? 'spin' : ''} />
      </button>

      {#if openDecisions.length > 0}
        <button
          type="button"
          class="start-review-btn"
          onclick={() => openCard(openDecisions[0], 'actions')}
        >
          <span>Review ({openDecisions.length})</span>
          <ChevronRight size={13} />
        </button>
      {/if}
    </div>
  </header>

  <div class="gc-scroll">
    {#if isEmpty}
      <div class="gc-empty-wrap">
        <div class="gc-empty">
          <Layers size={20} />
          <h3>All caught up</h3>
          <p>
            Linear mentions, comments, assignments, and Clankers swarm decisions will appear here.
          </p>
        </div>
      </div>
    {:else}
      <!-- Linear Inbox Notifications (dense hairline-separated rows) -->
      {#if showLinearSection && linearNotifications.length > 0}
        <div class="inbox-section-bar">
          <span>Linear notifications</span>
          <span class="sec-meta">
            {unreadLinearCount > 0 ? `${unreadLinearCount} unread` : `${linearNotifications.length}`}
          </span>
        </div>

        <div class="linear-notif-list" role="list" aria-label="Linear notifications">
          {#each linearNotifications as notif (notif.id)}
            {@const isUnread = !notif.read_at}
            {@const kind = notificationKind(notif)}
            {@const linkedChat = findLinkedChat(notif.issue_id)}
            <div class="notif-row" class:unread={isUnread} role="listitem">
              <button
                type="button"
                class="notif-main-btn"
                title="Open in Linear"
                onclick={() => openNotification(notif)}
              >
                <span class="unread-slot">
                  {#if isUnread}
                    <span class="unread-dot" aria-label="Unread"></span>
                  {/if}
                </span>

                {#if notif.actor_avatar_url}
                  <img class="notif-avatar" src={notif.actor_avatar_url} alt="" />
                {:else}
                  <span class="notif-avatar fallback" aria-hidden="true">
                    {actorInitials(notif.actor_name)}
                  </span>
                {/if}

                <div class="notif-body">
                  <div class="notif-line-1">
                    <span class="actor-name">{notif.actor_name || 'Linear'}</span>
                    <span class="notif-verb">
                      {#if kind === 'mention'}
                        <AtSign size={10.5} />
                      {:else if kind === 'assign'}
                        <UserCheck size={10.5} />
                      {:else if kind === 'comment'}
                        <MessageSquare size={10.5} />
                      {:else}
                        <Bell size={10.5} />
                      {/if}
                      <span>{notificationActionText(notif)}</span>
                    </span>
                    {#if notif.issue_identifier}
                      <span class="notif-sep">·</span>
                      <span class="notif-issue-id">{notif.issue_identifier}</span>
                    {/if}
                  </div>

                  <div class="notif-line-2">
                    <LinearStatusIcon
                      stateType={notif.issue_state?.state_type}
                      stateName={notif.issue_state?.name}
                      color={notif.issue_state?.color}
                      size={13}
                    />
                    <span class="notif-issue-title">{notif.issue_title || 'Linear issue'}</span>
                    <ExternalLink size={11} class="notif-ext-ico" />
                  </div>

                  {#if notif.comment_body}
                    <p class="notif-snippet">{cleanSnippet(notif.comment_body)}</p>
                  {/if}
                </div>

                <span class="notif-time">{formatRelativeTime(notif.created_at)}</span>
              </button>

              <div class="notif-row-actions">
                {#if linkedChat}
                  <button
                    type="button"
                    class="notif-chat-btn is-linked"
                    title={`Open linked chat #${linkedChat.slug}`}
                    onclick={(e) => {
                      e.stopPropagation();
                      if (isUnread) void store.markLinearNotificationRead(notif.id);
                      void store.selectThread(linkedChat.id);
                    }}
                  >
                    <Hash size={11} />
                    <span>Open chat</span>
                  </button>
                {:else}
                  <button
                    type="button"
                    class="notif-chat-btn"
                    title="Start a new Clankers chat"
                    onclick={(e) => {
                      e.stopPropagation();
                      if (isUnread) void store.markLinearNotificationRead(notif.id);
                      store.openCreateThread();
                    }}
                  >
                    <MessageSquare size={11} />
                    <span>Start chat</span>
                  </button>
                {/if}

                {#if isUnread}
                  <button
                    type="button"
                    class="mark-read-btn"
                    title="Mark as read"
                    aria-label="Mark as read"
                    onclick={(e) => {
                      e.stopPropagation();
                      void store.markLinearNotificationRead(notif.id);
                    }}
                  >
                    <Check size={12.5} />
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}

      <!-- Clankers Swarm Action Cards -->
      {#if showHarnessSection && openDecisions.length > 0}
        <div class="inbox-section-bar">
          <span>Needs your input</span>
          <span class="sec-meta">{openDecisions.length}</span>
        </div>

        <div class="cards-list">
          {#each openDecisions as item (item.id)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <div
              class="decision-card clickable-card"
              role="button"
              tabindex="0"
              onclick={() => openCard(item, 'actions')}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  openCard(item, 'actions');
                }
              }}
            >
              <div class="card-head">
                <div class="card-actor">
                  <span class="dec-dot" aria-hidden="true"></span>
                  {#if item.sender_shape && item.sender_color}
                    <BotAvatar shape={item.sender_shape} color={item.sender_color} size={18} />
                  {/if}
                  <span class="actor-name">{item.sender_name}</span>
                  <span class="thread-chip">#{item.thread_slug}</span>
                </div>
                <span class="msg-time">{formatClockTime(item.updated_at)}</span>
              </div>

              <div class="dec-title">{stripAcpActivityMarkers(item.title)}</div>
              {#if item.content}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="dec-summary md-content" onclick={handleCardMarkdownClick}>
                  {@html renderThreadMarkdown(stripAcpActivityMarkers(item.content), knownBotNames)}
                </div>
              {/if}

              <div class="slack-reply-bar">
                <div class="srb-left">
                  <MessageSquare size={11.5} />
                  <span class="srb-count">
                    {item.reply_count > 0
                      ? `${item.reply_count} ${item.reply_count === 1 ? 'reply' : 'replies'}`
                      : 'No replies yet'}
                  </span>
                </div>
                <span class="srb-cta">
                  <span>Open</span>
                  <ChevronRight size={12.5} />
                </span>
              </div>
            </div>
          {/each}
        </div>
      {/if}

      {#if showHarnessSection && recentCards.length > 0}
        <div class="inbox-section-bar">
          <span>Recent swarm updates &amp; resolved</span>
          <span class="sec-meta">{recentCards.length}</span>
        </div>

        <div class="cards-list">
          {#each recentCards as item (item.id)}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
            <div
              class="update-card clickable-card"
              class:is-outcome={item.kind === 'outcome' || item.resolved}
              role="button"
              tabindex="0"
              onclick={() => openCard(item, 'all')}
              onkeydown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  openCard(item, 'all');
                }
              }}
            >
              <div class="card-head">
                <div class="card-actor">
                  {#if item.resolved}
                    <Check size={12.5} class="resolved-check-icon" />
                  {/if}
                  {#if item.sender_shape && item.sender_color}
                    <BotAvatar shape={item.sender_shape} color={item.sender_color} size={18} />
                  {/if}
                  <span class="actor-name">{item.sender_name}</span>
                  <span class="kind-label">
                    {item.resolved ? 'Resolved' : item.kind === 'outcome' ? 'Summary' : 'Update'}
                  </span>
                  <span class="thread-chip">#{item.thread_slug}</span>
                </div>
                <span class="msg-time">{formatClockTime(item.updated_at)}</span>
              </div>

              {#if item.title}
                <div class="update-title">{stripAcpActivityMarkers(item.title)}</div>
              {/if}
              {#if item.resolved && item.resolution}
                <p class="update-body">Answer: <strong>{stripAcpActivityMarkers(item.resolution)}</strong></p>
              {:else if item.kind === 'outcome' && item.content}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="update-body md-content outcome-md-preview" onclick={handleCardMarkdownClick}>
                  {@html renderThreadMarkdown(stripAcpActivityMarkers(item.content), knownBotNames)}
                </div>
              {:else if item.content}
                <p class="update-body">{stripAcpActivityMarkers(item.content)}</p>
              {/if}

              <div class="slack-reply-bar">
                <div class="srb-left">
                  <MessageSquare size={11.5} />
                  <span class="srb-count">
                    {item.reply_count > 0
                      ? `${item.reply_count} ${item.reply_count === 1 ? 'reply' : 'replies'}`
                      : 'Discuss'}
                  </span>
                </div>
                <span class="srb-cta">
                  <span>Open</span>
                  <ChevronRight size={12.5} />
                </span>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .global-cards-shell {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-chat);
  }

  /* 40px flat Linear header */
  .gc-hdr {
    height: 40px;
    padding: 0 18px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-shrink: 0;
  }

  .gc-hdr-left,
  .gc-hdr-right {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .hdr-title {
    margin: 0;
    font-size: 13px;
    font-weight: 550;
    color: var(--text-strong);
  }

  .inbox-pills {
    display: flex;
    align-items: center;
    gap: 2px;
  }

  .inbox-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 8px;
    border-radius: 5px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .inbox-pill:hover {
    color: var(--text-primary);
    background: var(--sidebar-row-hover);
  }

  .inbox-pill.selected {
    background: var(--bg-surface-hover);
    border-color: var(--border-subtle);
    color: var(--text-strong);
  }

  .pill-count {
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
    padding: 0 5px;
    height: 16px;
    line-height: 16px;
    border-radius: 4px;
    background: var(--bg-surface);
    color: var(--text-secondary);
  }

  .pill-count.is-indigo {
    background: rgba(94, 106, 210, 0.22);
    color: #9ba5ff;
  }

  .pill-count.is-warn {
    background: rgba(217, 155, 38, 0.2);
    color: #fbbf24;
  }

  .refresh-icon-btn {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .refresh-icon-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .start-review-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 9px;
    border-radius: 5px;
    background: var(--accent-color, #5e6ad2);
    border: none;
    color: #ffffff;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .start-review-btn:hover {
    background: var(--accent-hover, #6c77e0);
  }

  .gc-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 36px;
  }

  .gc-empty-wrap {
    padding: 48px 24px;
    max-width: 520px;
    margin: 0 auto;
  }

  .gc-empty {
    text-align: center;
    padding: 40px 24px;
    border-radius: 8px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
  }

  .gc-empty h3 {
    margin: 0;
    color: var(--text-strong);
    font-size: 14px;
    font-weight: 550;
  }

  .gc-empty p {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
  }

  .inbox-section-bar {
    height: 30px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    font-weight: 500;
    color: var(--text-muted);
    background: rgba(255, 255, 255, 0.016);
    border-bottom: 1px solid var(--border-subtle);
  }

  :global(:root[data-theme="light"]) .inbox-section-bar {
    background: #f8f9fa;
  }

  .sec-meta {
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
  }

  /* Dense hairline-separated Linear notification rows */
  .linear-notif-list {
    display: flex;
    flex-direction: column;
  }

  .notif-row {
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--border-subtle);
    transition: background 0.08s ease;
  }

  .notif-row.unread {
    background: rgba(94, 106, 210, 0.045);
  }

  .notif-row:hover {
    background: var(--sidebar-row-hover);
  }

  .notif-main-btn {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 10px 14px 10px 12px;
    text-align: left;
    cursor: pointer;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    color: var(--text-primary);
  }

  .unread-slot {
    width: 10px;
    padding-top: 8px;
    display: inline-flex;
    justify-content: center;
    flex-shrink: 0;
  }

  .unread-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--accent-color, #5e6ad2);
  }

  .notif-avatar {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    object-fit: cover;
    flex-shrink: 0;
    margin-top: 1px;
  }

  .notif-avatar.fallback {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(94, 106, 210, 0.25);
    color: #c2c8ff;
    font-size: 9.5px;
    font-weight: 600;
  }

  .notif-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .notif-line-1 {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-secondary);
    flex-wrap: wrap;
  }

  .notif-verb {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--text-secondary);
  }

  .notif-sep {
    color: var(--text-muted);
  }

  .notif-issue-id {
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
  }

  .notif-line-2 {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .notif-issue-title {
    font-size: 13px;
    font-weight: 500;
    color: var(--text-strong);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .notif-snippet {
    margin: 0;
    font-size: 12px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .notif-time {
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
    flex-shrink: 0;
    padding-top: 2px;
  }

  :global(.notif-ext-ico) {
    color: var(--text-muted);
    flex-shrink: 0;
    opacity: 0;
    transition: opacity 0.1s ease;
  }

  .notif-row:hover :global(.notif-ext-ico) {
    opacity: 0.85;
  }

  .notif-row-actions {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-right: 14px;
    flex-shrink: 0;
  }

  .notif-chat-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 8px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
  }

  .notif-chat-btn:hover {
    background: var(--bg-surface-hover);
    border-color: var(--border-medium);
    color: var(--text-strong);
  }

  .notif-chat-btn.is-linked {
    background: var(--accent-soft, rgba(94, 106, 210, 0.14));
    border-color: var(--accent-border, rgba(94, 106, 210, 0.32));
    color: #9ba5ff;
  }

  .mark-read-btn {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    flex-shrink: 0;
    opacity: 0.7;
    transition: opacity 0.1s ease, border-color 0.1s ease, color 0.1s ease;
  }

  .notif-row:hover .mark-read-btn,
  .mark-read-btn:focus-visible {
    opacity: 1;
  }

  .mark-read-btn:hover {
    border-color: var(--accent-color, #5e6ad2);
    color: var(--text-strong);
  }

  /* Refined Linear-surface Clankers Action Cards */
  .cards-list {
    display: flex;
    flex-direction: column;
  }

  .decision-card,
  .update-card {
    padding: 13px 18px;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
    transition: background 0.1s ease;
  }

  .clickable-card {
    cursor: pointer;
  }

  .clickable-card:hover {
    background: var(--sidebar-row-hover);
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .card-actor {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .dec-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #d99b26;
    flex-shrink: 0;
  }

  :global(.resolved-check-icon) {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .actor-name {
    font-size: 12.5px;
    font-weight: 550;
    color: var(--text-strong);
  }

  .kind-label,
  .thread-chip,
  .msg-time {
    font-size: 11.5px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .dec-title,
  .update-title {
    font-size: 13.5px;
    font-weight: 550;
    color: var(--text-strong);
    line-height: 1.38;
  }

  .dec-summary,
  .update-body {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .outcome-md-preview {
    max-height: 200px;
    overflow: hidden;
    color: var(--text-primary);
  }

  .outcome-md-preview :global(h1),
  .outcome-md-preview :global(h2),
  .outcome-md-preview :global(h3),
  .outcome-md-preview :global(h4) {
    font-size: 12.5px;
    margin: 8px 0 4px;
  }

  .outcome-md-preview :global(h1:first-child),
  .outcome-md-preview :global(h2:first-child),
  .outcome-md-preview :global(h3:first-child),
  .outcome-md-preview :global(h4:first-child) {
    margin-top: 0;
  }

  .outcome-md-preview :global(p) {
    margin: 0 0 6px;
  }

  .outcome-md-preview :global(ul),
  .outcome-md-preview :global(ol) {
    margin: 4px 0 6px;
    padding-left: 16px;
  }

  .outcome-md-preview :global(li) {
    margin: 2px 0;
  }

  .outcome-md-preview :global(:last-child) {
    margin-bottom: 0;
  }

  .slack-reply-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 3px;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .srb-left,
  .srb-cta {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .srb-cta {
    color: var(--text-secondary);
    font-weight: 500;
  }

  .clickable-card:hover .srb-cta {
    color: var(--text-strong);
  }
</style>
