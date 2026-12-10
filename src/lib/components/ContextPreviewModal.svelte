<script lang="ts">
  import {
    X,
    ExternalLink,
    ArrowRight,
    Folder,
    FolderGit2,
    Hash,
    Ticket,
    User,
    Calendar,
    MessageSquare,
    Loader2
  } from 'lucide-svelte';
  import LinearStatusIcon from './LinearStatusIcon.svelte';
  import { api } from '../api';
  import { renderMarkdown, handleMarkdownClickEvent, stripAcpActivityMarkers } from '../markdown';
  import { store } from '../stores/app.svelte';
  import type { LinearIssueDetail, Thread, ThreadMessage } from '../types';

  const ref = $derived(store.contextPreviewRef);

  let dialogEl = $state<HTMLDivElement | null>(null);
  let ticketDetail = $state<LinearIssueDetail | null>(null);
  let ticketLoading = $state(false);
  let ticketError = $state<string | null>(null);

  let chatDetail = $state<Thread | null>(null);
  let chatMessages = $state<ThreadMessage[]>([]);
  let chatLoading = $state(false);

  // Resolve local & Linear workspace entities synchronously
  const localProject = $derived(
    ref?.kind === 'project'
      ? (store.projects.find((p) => p.id === ref.id) ?? null)
      : null
  );
  const linearProject = $derived(
    ref?.kind === 'project' && !localProject
      ? (store.linearWorkspace?.projects.find((p) => p.id === ref.id) ?? null)
      : null
  );
  const linearProjectMapping = $derived(
    linearProject
      ? store.getLinearRepoMapping(linearProject.id, linearProject.team_ids[0] ?? null)
      : null
  );

  const linearUser = $derived(
    ref?.kind === 'person'
      ? (store.linearWorkspace?.users.find(
          (u) =>
            u.id === ref.id ||
            (ref.url && u.url && u.url.toLowerCase() === ref.url.toLowerCase())
        ) ?? null)
      : null
  );

  const cachedChat = $derived(
    ref?.kind === 'chat'
      ? (store.threads.find((t) => t.id === ref.id) ?? null)
      : null
  );

  const activeChat = $derived(chatDetail ?? cachedChat);

  // Move focus into the dialog when opened and restore on close
  $effect(() => {
    if (!ref || !dialogEl) return;
    const prev = document.activeElement as HTMLElement | null;
    dialogEl.focus();
    return () => {
      if (prev && typeof prev.focus === 'function' && document.contains(prev)) {
        prev.focus();
      }
    };
  });

  // Fetch remote detail for tickets & chats when preview opens
  $effect(() => {
    const current = ref;
    ticketDetail = null;
    ticketError = null;
    ticketLoading = false;
    chatDetail = null;
    chatMessages = [];
    chatLoading = false;

    if (!current) return;

    let cancelled = false;

    if (current.kind === 'ticket' && current.id) {
      ticketLoading = true;
      api
        .getLinearIssue(current.id)
        .then((detail) => {
          if (!cancelled) ticketDetail = detail;
        })
        .catch((err: any) => {
          if (!cancelled) ticketError = err?.message || 'Unable to load ticket details';
        })
        .finally(() => {
          if (!cancelled) ticketLoading = false;
        });
    } else if (current.kind === 'chat' && current.id) {
      chatLoading = true;
      Promise.all([
        api.getThread(current.id).catch(() => null),
        api.listThreadMessages(current.id).catch(() => [] as ThreadMessage[])
      ])
        .then(([thr, msgs]) => {
          if (cancelled) return;
          if (thr) chatDetail = thr;
          chatMessages = msgs.filter((m) => m.sender_type !== 'system').slice(-3);
        })
        .finally(() => {
          if (!cancelled) chatLoading = false;
        });
    }

    return () => {
      cancelled = true;
    };
  });

  function closeModal() {
    store.closeContextPreview();
  }

  function openExternal(url: string) {
    if (window.clankers?.openExternal) {
      void window.clankers.openExternal(url);
    } else {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

  function resolveTicketUrl(): string | null {
    if (ticketDetail?.url) return ticketDetail.url;
    if (ref?.url) return ref.url;
    const orgKey = store.linearWorkspace?.organization?.url_key;
    const identifier = ticketDetail?.identifier || ref?.label;
    if (orgKey && identifier) {
      return `https://linear.app/${encodeURIComponent(orgKey)}/issue/${encodeURIComponent(identifier)}`;
    }
    return null;
  }

  function resolvePersonUrl(): string | null {
    return linearUser?.url || ref?.url || null;
  }

  function shortenPath(p?: string | null): string {
    if (!p) return '';
    return p.replace(/^\/Users\/[^/]+/, '~');
  }

  function userInitials(name?: string | null): string {
    const clean = (name || '?').trim();
    const parts = clean.split(/\s+/);
    if (parts.length >= 2) return `${parts[0][0] ?? ''}${parts[1][0] ?? ''}`.toUpperCase();
    return clean.slice(0, 2).toUpperCase();
  }

  function escapeHtml(str: string): string {
    return str
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;');
  }

  function renderRichMarkdown(text: string): string {
    const raw = renderMarkdown(text || '');
    const allUsers = store.linearWorkspace?.users ?? [];
    return raw.replace(
      /<a\s+href="(https:\/\/linear\.app\/[^"]+\/profiles\/([^"/?#]+)[^"]*)"([^>]*)>([\s\S]*?)<\/a>/gi,
      (_match, href: string, rawHandle: string, attrs: string, inner: string) => {
        const cleanInner = inner.replace(/<[^>]+>/g, '').trim();
        let displayLabel = cleanInner;
        if (!displayLabel || /^https?:\/\//i.test(displayLabel)) {
          const matched = allUsers.find(
            (u) =>
              (u.url && u.url.toLowerCase() === href.toLowerCase()) ||
              u.display_name.toLowerCase() === decodeURIComponent(rawHandle).toLowerCase()
          );
          displayLabel =
            matched?.display_name || matched?.name || decodeURIComponent(rawHandle);
        }
        const normalized = displayLabel.replace(/^@+/, '');
        const hasClass = /\bclass="/i.test(attrs);
        const nextAttrs = hasClass
          ? attrs.replace(/\bclass="([^"]*)"/i, 'class="$1 mention-pill"')
          : `${attrs} class="mention-pill"`;
        return `<a href="${href}"${nextAttrs}>@${escapeHtml(normalized)}</a>`;
      }
    );
  }

  function handleMdClick(e: MouseEvent) {
    handleMarkdownClickEvent(e, {
      onCopyCode: (code) => store.copyText(code, 'Code copied'),
      onOpenUrl: (href) => openExternal(href)
    });
  }

  function jumpToChat() {
    if (!ref || ref.kind !== 'chat') return;
    const id = ref.id;
    closeModal();
    void store.selectThread(id);
  }

  function formatDateShort(iso?: string | null): string {
    if (!iso) return '';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
  }
</script>

{#if ref}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="preview-backdrop" onclick={closeModal}>
    <div
      bind:this={dialogEl}
      class="preview-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="ctx-preview-heading"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <!-- Top Bar -->
      <header class="preview-hdr">
        <div class="hdr-left">
          {#if ref.kind === 'ticket'}
            {#if ticketDetail?.state}
              <LinearStatusIcon
                stateType={ticketDetail.state.state_type}
                stateName={ticketDetail.state.name}
                color={ticketDetail.state.color}
                size={14}
              />
            {:else}
              <Ticket size={14} class="hdr-ico is-ticket" />
            {/if}
            <span class="hdr-id">{ticketDetail?.identifier || ref.label}</span>
            <span class="hdr-kind-tag">Linear ticket</span>
          {:else if ref.kind === 'project'}
            <Folder
              size={14}
              style="color: {localProject?.color || linearProject?.color || '#5e6ad2'}"
            />
            <span class="hdr-kind-tag">
              {linearProject ? 'Linear project' : 'Local repo'}
            </span>
          {:else if ref.kind === 'chat'}
            <Hash size={14} class="hdr-ico is-chat" />
            <span class="hdr-id">#{activeChat?.slug || ref.label}</span>
            {#if activeChat?.workflow?.stage}
              <span class="hdr-kind-tag">{activeChat.workflow.stage}</span>
            {/if}
          {:else}
            <User size={14} class="hdr-ico is-person" />
            <span class="hdr-kind-tag">Teammate</span>
          {/if}
        </div>

        <button
          type="button"
          class="close-btn"
          aria-label="Close preview"
          onclick={closeModal}
        >
          <X size={14} />
        </button>
      </header>

      <!-- Scrollable Body -->
      <div class="preview-body">
        {#if ref.kind === 'ticket'}
          <h2 id="ctx-preview-heading" class="preview-title">
            {ticketDetail?.title || ref.subtitle || ref.label}
          </h2>

          {#if ticketLoading}
            <div class="loading-row" role="status">
              <Loader2 size={14} class="spin" />
              <span>Loading ticket details from Linear…</span>
            </div>
            <div class="skeleton-block">
              <div class="skel-line w-85"></div>
              <div class="skel-line w-100"></div>
              <div class="skel-line w-65"></div>
            </div>
          {:else if ticketError}
            <p class="error-text" role="alert">{ticketError}</p>
          {:else if ticketDetail}
            <!-- Metadata pills -->
            <div class="meta-pills">
              {#if ticketDetail.state}
                <span class="meta-pill">
                  <LinearStatusIcon
                    stateType={ticketDetail.state.state_type}
                    stateName={ticketDetail.state.name}
                    color={ticketDetail.state.color}
                    size={12}
                  />
                  <span>{ticketDetail.state.name}</span>
                </span>
              {/if}
              {#if ticketDetail.priority_label}
                <span class="meta-pill">{ticketDetail.priority_label}</span>
              {/if}
              {#if ticketDetail.project_name}
                <span class="meta-pill">
                  <Folder size={11} />
                  <span>{ticketDetail.project_name}</span>
                </span>
              {/if}
              {#if ticketDetail.assignee_name}
                <span class="meta-pill">
                  <User size={11} />
                  <span>{ticketDetail.assignee_name}</span>
                </span>
              {/if}
              {#each ticketDetail.labels as lbl (lbl.id)}
                <span class="meta-pill">
                  <span class="lbl-dot" style:background={lbl.color}></span>
                  <span>{lbl.name}</span>
                </span>
              {/each}
            </div>

            <!-- Description -->
            <div class="section-block">
              <div class="section-lbl">Description</div>
              {#if ticketDetail.description?.trim()}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="md-content preview-md selectable" onclick={handleMdClick}>
                  <!-- eslint-disable-next-line svelte/no-at-html-tags -->
                  {@html renderRichMarkdown(ticketDetail.description)}
                </div>
              {:else}
                <p class="empty-muted">No description provided.</p>
              {/if}
            </div>

            <!-- Recent comments preview (up to 3) -->
            {#if ticketDetail.comments.length > 0}
              {@const recentComments = ticketDetail.comments.slice(-3)}
              <div class="section-block">
                <div class="section-lbl">
                  <MessageSquare size={11.5} />
                  <span>Recent comments ({ticketDetail.comments.length})</span>
                </div>
                <div class="comments-preview">
                  {#each recentComments as c (c.id)}
                    <div class="comment-mini">
                      <div class="comment-mini-hdr">
                        <strong>{c.user_name}</strong>
                        <span>{formatDateShort(c.created_at)}</span>
                      </div>
                      <!-- svelte-ignore a11y_click_events_have_key_events -->
                      <!-- svelte-ignore a11y_no_static_element_interactions -->
                      <div class="md-content comment-mini-body selectable" onclick={handleMdClick}>
                        <!-- eslint-disable-next-line svelte/no-at-html-tags -->
                        {@html renderRichMarkdown(c.body)}
                      </div>
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
          {/if}
        {:else if ref.kind === 'project'}
          <h2 id="ctx-preview-heading" class="preview-title">
            {localProject?.name || linearProject?.name || ref.label}
          </h2>

          <div class="meta-pills">
            {#if localProject?.path}
              <span class="meta-pill mono">
                <FolderGit2 size={11.5} />
                <span>{shortenPath(localProject.path)}</span>
              </span>
            {/if}
            {#if linearProject?.state}
              <span class="meta-pill">{linearProject.state}</span>
            {/if}
            {#if linearProject}
              <span class="meta-pill">
                {Math.round((linearProject.progress || 0) * 100)}% complete
              </span>
            {/if}
            {#if linearProject?.lead_name}
              <span class="meta-pill">
                <User size={11} />
                <span>{linearProject.lead_name}</span>
              </span>
            {/if}
            {#if linearProject?.target_date}
              <span class="meta-pill">
                <Calendar size={11} />
                <span>{formatDateShort(linearProject.target_date)}</span>
              </span>
            {/if}
            {#if linearProjectMapping?.repo_path}
              <span class="meta-pill mono">
                <FolderGit2 size={11.5} />
                <span>{shortenPath(linearProjectMapping.repo_path)}</span>
              </span>
            {/if}
          </div>

          <div class="section-block">
            <div class="section-lbl">Description</div>
            {#if (localProject?.description || linearProject?.description || '').trim()}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="md-content preview-md selectable" onclick={handleMdClick}>
                <!-- eslint-disable-next-line svelte/no-at-html-tags -->
                {@html renderRichMarkdown(
                  localProject?.description || linearProject?.description || ''
                )}
              </div>
            {:else if ref.subtitle && !localProject?.path}
              <p class="preview-plain">{ref.subtitle}</p>
            {:else}
              <p class="empty-muted">No description yet.</p>
            {/if}
          </div>
        {:else if ref.kind === 'chat'}
          <h2 id="ctx-preview-heading" class="preview-title">
            {activeChat?.title || ref.subtitle || `#${ref.label}`}
          </h2>

          {#if activeChat?.linear_issue_identifier || activeChat?.projects?.length}
            <div class="meta-pills">
              {#if activeChat?.linear_issue_identifier}
                <span class="meta-pill mono">
                  <Ticket size={11} />
                  <span>{activeChat.linear_issue_identifier}</span>
                </span>
              {/if}
              {#each activeChat?.projects ?? [] as proj (proj.id)}
                <span class="meta-pill">
                  <Folder size={11} style="color: {proj.color}" />
                  <span>{proj.name}</span>
                </span>
              {/each}
            </div>
          {/if}

          {#if chatLoading && !activeChat}
            <div class="loading-row" role="status">
              <Loader2 size={14} class="spin" />
              <span>Loading chat summary…</span>
            </div>
          {:else}
            {#if activeChat?.workflow?.goal || activeChat?.topic}
              <div class="section-block">
                <div class="section-lbl">Goal / Topic</div>
                <p class="preview-plain selectable">
                  {activeChat.workflow?.goal || activeChat.topic}
                </p>
              </div>
            {/if}

            {#if activeChat?.workflow?.spec_markdown || activeChat?.workflow?.context_summary}
              <div class="section-block">
                <div class="section-lbl">Spec / Context Summary</div>
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="md-content preview-md selectable" onclick={handleMdClick}>
                  <!-- eslint-disable-next-line svelte/no-at-html-tags -->
                  {@html renderRichMarkdown(
                    activeChat.workflow?.spec_markdown ||
                      activeChat.workflow?.context_summary ||
                      ''
                  )}
                </div>
              </div>
            {:else if chatMessages.length > 0}
              <div class="section-block">
                <div class="section-lbl">Recent messages</div>
                <div class="comments-preview">
                  {#each chatMessages as m (m.id)}
                    <div class="comment-mini">
                      <div class="comment-mini-hdr">
                        <strong>{m.sender_name}</strong>
                        <span>{formatDateShort(m.created_at)}</span>
                      </div>
                      <p class="chat-msg-snip selectable">
                        {stripAcpActivityMarkers(m.content).slice(0, 260)}
                        {m.content.length > 260 ? '…' : ''}
                      </p>
                    </div>
                  {/each}
                </div>
              </div>
            {/if}
          {/if}
        {:else}
          <!-- Person preview -->
          <div class="person-card">
            {#if linearUser?.avatar_url}
              <img class="person-avatar" src={linearUser.avatar_url} alt="" />
            {:else}
              <span class="person-avatar fallback" aria-hidden="true">
                {userInitials(linearUser?.display_name || linearUser?.name || ref.label)}
              </span>
            {/if}
            <div class="person-info">
              <h2 id="ctx-preview-heading" class="preview-title">
                {linearUser?.display_name || ref.label}
              </h2>
              {#if linearUser?.name && linearUser.name !== linearUser.display_name}
                <div class="person-sub">{linearUser.name}</div>
              {/if}
              {#if linearUser?.email || ref.subtitle}
                <div class="person-email selectable">{linearUser?.email || ref.subtitle}</div>
              {/if}
            </div>
          </div>
        {/if}
      </div>

      <!-- Footer -->
      <footer class="preview-ftr">
        <button type="button" class="ftr-btn ghost" onclick={closeModal}>Close</button>

        {#if ref.kind === 'ticket'}
          {@const ticketUrl = resolveTicketUrl()}
          {#if ticketUrl}
            <button
              type="button"
              class="ftr-btn primary"
              onclick={() => openExternal(ticketUrl)}
            >
              <span>Open in Linear</span>
              <ExternalLink size={12} />
            </button>
          {/if}
        {:else if ref.kind === 'project'}
          {@const projUrl = linearProject?.url || ref.url}
          {#if projUrl}
            <button
              type="button"
              class="ftr-btn primary"
              onclick={() => openExternal(projUrl)}
            >
              <span>Open in Linear</span>
              <ExternalLink size={12} />
            </button>
          {/if}
        {:else if ref.kind === 'chat'}
          <button type="button" class="ftr-btn primary" onclick={jumpToChat}>
            <span>Jump to Chat</span>
            <ArrowRight size={12.5} />
          </button>
        {:else if ref.kind === 'person'}
          {@const personUrl = resolvePersonUrl()}
          {#if personUrl}
            <button
              type="button"
              class="ftr-btn primary"
              onclick={() => openExternal(personUrl)}
            >
              <span>Open Profile in Linear</span>
              <ExternalLink size={12} />
            </button>
          {/if}
        {/if}
      </footer>
    </div>
  </div>
{/if}

<style>
  .preview-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.54);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding: 9vh 20px 24px;
    z-index: 930;
  }

  .preview-dialog {
    width: 100%;
    max-width: 600px;
    max-height: 78vh;
    background: var(--bg-elevated, var(--bg-surface));
    border: 1px solid var(--border-medium);
    border-radius: 10px;
    box-shadow: 0 22px 64px rgba(0, 0, 0, 0.58);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .preview-hdr {
    height: 40px;
    padding: 0 12px 0 16px;
    border-bottom: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-shrink: 0;
  }

  .hdr-left {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .hdr-id {
    font-family: var(--font-mono);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    font-weight: 600;
    color: var(--text-strong);
  }

  .hdr-kind-tag {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-muted);
    text-transform: capitalize;
  }

  :global(.hdr-ico.is-ticket) {
    color: #9ba5ff;
  }

  :global(.hdr-ico.is-chat) {
    color: #fbbf24;
  }

  :global(.hdr-ico.is-person) {
    color: #d8b4fe;
  }

  .close-btn {
    width: 24px;
    height: 24px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .close-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-strong);
  }

  .preview-body {
    flex: 1;
    overflow-y: auto;
    padding: 18px 20px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .preview-title {
    margin: 0;
    font-size: 18px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-strong);
    line-height: 1.32;
  }

  .meta-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .meta-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    padding: 0 8px;
    border-radius: 5px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
  }

  .meta-pill.mono {
    font-family: var(--font-mono);
    font-size: 11px;
  }

  .lbl-dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    flex-shrink: 0;
  }

  .section-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-top: 12px;
    border-top: 1px solid var(--border-subtle);
  }

  .section-lbl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-muted);
  }

  .preview-md {
    font-size: 13.5px;
    line-height: 1.6;
    color: var(--text-primary);
  }

  .preview-plain {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--text-primary);
    white-space: pre-wrap;
  }

  .empty-muted {
    margin: 0;
    font-size: 12.5px;
    color: var(--text-muted);
    font-style: italic;
  }

  .loading-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--text-muted);
  }

  .skeleton-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .skel-line {
    height: 12px;
    border-radius: 4px;
    background: var(--bg-surface-hover);
    opacity: 0.65;
  }

  .skel-line.w-85 {
    width: 85%;
  }

  .skel-line.w-100 {
    width: 100%;
  }

  .skel-line.w-65 {
    width: 65%;
  }

  .error-text {
    margin: 0;
    padding: 9px 11px;
    border-radius: 6px;
    background: rgba(229, 72, 77, 0.12);
    border: 1px solid rgba(229, 72, 77, 0.28);
    color: #f87171;
    font-size: 12.5px;
  }

  .comments-preview {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .comment-mini {
    padding: 9px 11px;
    border-radius: 7px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
  }

  .comment-mini-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11.5px;
    color: var(--text-muted);
    margin-bottom: 4px;
  }

  .comment-mini-hdr strong {
    color: var(--text-primary);
    font-weight: 550;
  }

  .comment-mini-body {
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text-secondary);
  }

  .chat-msg-snip {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.48;
    color: var(--text-secondary);
    white-space: pre-wrap;
  }

  .person-card {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 0;
  }

  .person-avatar {
    width: 44px;
    height: 44px;
    border-radius: 999px;
    object-fit: cover;
    flex-shrink: 0;
  }

  .person-avatar.fallback {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(94, 106, 210, 0.24);
    color: #c2c8ff;
    font-size: 15px;
    font-weight: 650;
  }

  .person-info {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .person-sub {
    font-size: 13px;
    color: var(--text-secondary);
  }

  .person-email {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--text-muted);
  }

  .preview-ftr {
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    flex-shrink: 0;
  }

  .ftr-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 11px;
    border-radius: 6px;
    border: 1px solid transparent;
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
  }

  .ftr-btn.ghost {
    background: transparent;
    border-color: var(--border-subtle);
    color: var(--text-secondary);
  }

  .ftr-btn.ghost:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .ftr-btn.primary {
    background: var(--accent-color, #5e6ad2);
    color: #ffffff;
  }

  .ftr-btn.primary:hover {
    background: var(--accent-hover, #6c77e0);
  }
</style>
