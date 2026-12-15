<script lang="ts">
  import { onMount } from 'svelte';
  import {
    CircleAlert,
    CircleCheck,
    FileText,
    GitBranch,
    Info,
    MessagesSquare,
    Network,
    X
  } from 'lucide-svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import ChatView from './lib/components/ChatView.svelte';
  import TeamPanel from './lib/components/TeamPanel.svelte';
  import ResizeHandle from './lib/components/ResizeHandle.svelte';
  import RobotAvatar from './lib/components/RobotAvatar.svelte';
  import {
    DRAWER_MIN_WIDTH,
    MIN_MAIN_WIDTH,
    SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MAX_WIDTH,
    SIDEBAR_MIN_WIDTH
  } from './lib/panelResize';
  import { store, type Toast } from './lib/stores/app.svelte';
  import { swarmStore } from './lib/stores/swarm.svelte';
  import { teamStore } from './lib/stores/team.svelte';

  const SIDEBAR_COLLAPSED_KEY = 'clankers.sidebarCollapsed';

  let shellEl = $state<HTMLElement | null>(null);
  let sidebarCollapsed = $state(readSidebarCollapsed());

  function readSidebarCollapsed(): boolean {
    try {
      return localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1';
    } catch {
      return false;
    }
  }

  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    try {
      localStorage.setItem(SIDEBAR_COLLAPSED_KEY, sidebarCollapsed ? '1' : '0');
    } catch {
      // Storage can be unavailable (private mode); the toggle still works for this session.
    }
  }

  const teamView = $derived(store.workspaceView === 'team');
  const breadcrumbChat = $derived(teamView ? null : store.activeChat);
  let brandIconFailed = $state(false);
  const teamCrumbPersona = $derived(
    teamStore.selectedPersona === 'all' ? undefined : teamStore.getPersona(teamStore.selectedPersona)
  );
  const breadcrumbProject = $derived(
    breadcrumbChat?.project_id
      ? (store.projects.find((p) => p.id === breadcrumbChat.project_id) ?? null)
      : null
  );
  const politeToasts = $derived(store.toasts.filter((t) => t.variant !== 'error'));
  const errorToasts = $derived(store.toasts.filter((t) => t.variant === 'error'));
  const hoveredToasts = new Set<string>();

  function pauseToastOnHover(id: string) {
    hoveredToasts.add(id);
    store.pauseToast(id);
  }

  function resumeToastOnLeave(id: string, el: HTMLElement) {
    hoveredToasts.delete(id);
    if (!el.contains(document.activeElement)) store.resumeToast(id);
  }

  function resumeToastOnBlur(id: string, e: FocusEvent) {
    const el = e.currentTarget as HTMLElement;
    if (e.relatedTarget instanceof Node && el.contains(e.relatedTarget)) return;
    if (!hoveredToasts.has(id)) store.resumeToast(id);
  }

  const isMacElectron =
    typeof window !== 'undefined' &&
    Boolean(window.clankers?.isElectron && window.clankers?.platform === 'darwin');
  const diffFileCount = $derived(store.activeGitDiff?.files?.length ?? 0);
  const sideChatCount = $derived(store.activeChatSideChats.length);
  /** Swarm to surface in the titlebar: strictly the clank linked to the active chat. */
  const pillSwarm = $derived(swarmStore.linkedSwarmForChat(store.activeChatId));
  const pillSwarmLive = $derived(pillSwarm?.status === 'live');
  const pillSwarmActive = $derived(pillSwarm?.active_members ?? 0);
  const docFileCount = $derived(store.chatMarkdownFiles.length);
  const docOpenCommentCount = $derived(store.totalOpenDocCommentCount);
  const docsTabOpen = $derived(
    !teamView && store.contextDrawerOpen && store.contextDrawerTab === 'docs'
  );
  const showDocsPill = $derived(
    Boolean(store.activeChatId) && (docFileCount > 0 || docOpenCommentCount > 0 || docsTabOpen)
  );
  const docsPillLabel = $derived.by(() => {
    const files = `${docFileCount} markdown ${docFileCount === 1 ? 'document' : 'documents'}`;
    const comments =
      docOpenCommentCount > 0
        ? `, ${docOpenCommentCount} draft ${docOpenCommentCount === 1 ? 'comment' : 'comments'}`
        : '';
    return `Open Docs (${files}${comments})`;
  });

  function openDocsPanel() {
    store.showChatWorkspace();
    store.openContextDrawer('docs');
  }

  /** Drawer controls belong to the chat workspace; using them from Team switches back first. */
  function openDrawerTab(tab: 'sidechat' | 'diff' | 'swarm') {
    store.showChatWorkspace();
    store.contextDrawerTab = tab;
    store.contextDrawerOpen = true;
  }

  function openSwarmPanel() {
    if (pillSwarm && pillSwarm.id !== swarmStore.selectedSwarmId) {
      void swarmStore.selectSwarm(pillSwarm.id);
    }
    openDrawerTab('swarm');
  }

  onMount(() => {
    void store.init();
  });

  $effect(() => {
    void store.activeChatId;
    void store.contextDrawerOpen;
    void store.contextDrawerTab;
    void store.settingsOpen;
    void store.settingsTab;
    void store.workspaceView;
    void store.sidebarTab;
    store.persistUiState();
  });

  // While the Team feed is on screen every persona message counts as seen.
  $effect(() => {
    if (store.workspaceView !== 'team') return;
    void teamStore.messages;
    teamStore.markSeen();
  });

  function openTeamWorkspace() {
    if (teamView && teamStore.selectedPersona === 'all') {
      store.showChatWorkspace();
      return;
    }
    store.openTeam('all');
  }

  $effect(() => {
    const themeSetting = store.settings.theme;
    const accentSetting = store.settings.accent;
    document.documentElement.dataset.accent = accentSetting;

    const applyTheme = (mode: 'light' | 'dark') => {
      document.documentElement.dataset.theme = mode;
    };

    if (themeSetting === 'Light') {
      applyTheme('light');
      return;
    }
    if (themeSetting === 'Dark') {
      applyTheme('dark');
      return;
    }

    const mq = window.matchMedia('(prefers-color-scheme: light)');
    applyTheme(mq.matches ? 'light' : 'dark');
    const onChange = (ev: MediaQueryListEvent) => applyTheme(ev.matches ? 'light' : 'dark');
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  });

  function handleGlobalKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey) {
      const k = e.key.toLowerCase();
      if (k === 'b' && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        toggleSidebar();
      } else if (k === 'k') {
        e.preventDefault();
        store.searchOpen = !store.searchOpen;
      } else if (k === 'n') {
        e.preventDefault();
        store.newChat();
      } else if (k === ',') {
        e.preventDefault();
        // Open-only: closing goes through Modal so its unsaved-changes guard applies.
        store.settingsOpen = true;
      } else if (e.key === '\\' || k === '.') {
        e.preventDefault();
        store.toggleContextDrawer();
      }
    } else if (e.key === 'Escape') {
      if (e.defaultPrevented) return;
      if (store.lightboxAttachment) store.lightboxAttachment = null;
      else if (store.handoffModalOpen) store.handoffModalOpen = false;
      else if (store.projectModalOpen) {
        store.projectModalOpen = false;
        store.editingProject = null;
      } else if (store.searchOpen) store.searchOpen = false;
      else if (store.settingsOpen) store.settingsOpen = false;
      else if (store.contextDrawerOpen && !teamView) store.contextDrawerOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<div class="app-frame">
  <header
    class="app-titlebar"
    class:mac-inset={isMacElectron}
    aria-label="Application title bar"
  >
    <span class="app-titlebar-brand-wrap">
      {#if !brandIconFailed}
        <img
          class="app-titlebar-icon"
          src="./icon.png"
          alt=""
          aria-hidden="true"
          width="20"
          height="20"
          draggable="false"
          onerror={() => (brandIconFailed = true)}
        />
      {/if}
      <span class="app-titlebar-brand">Roger</span>
    </span>

    {#if teamView}
      <nav class="titlebar-breadcrumb" aria-label="Current view">
        {#if teamCrumbPersona}
          <span class="crumb-project">Team</span>
          <span class="crumb-sep" aria-hidden="true">›</span>
          <RobotAvatar
            avatar={teamCrumbPersona.avatar}
            personaId={teamCrumbPersona.id}
            name={teamCrumbPersona.name}
            initials={teamCrumbPersona.initials}
            accent={teamCrumbPersona.accent}
            size={16}
          />
          <span class="crumb-chat" aria-current="page">{teamCrumbPersona.name}</span>
        {:else}
          <span class="crumb-chat" aria-current="page">Team</span>
        {/if}
      </nav>
    {:else if breadcrumbChat}
      <nav class="titlebar-breadcrumb" aria-label="Current chat">
        {#if breadcrumbProject}
          <span class="crumb-project" title={breadcrumbProject.path}>
            <span
              class="crumb-project-dot"
              style:background={breadcrumbProject.color || 'var(--text-muted)'}
              aria-hidden="true"
            ></span>
            {breadcrumbProject.name}
          </span>
          <span class="crumb-sep" aria-hidden="true">›</span>
        {/if}
        <span class="crumb-chat" aria-current="page" title={breadcrumbChat.title}>
          {breadcrumbChat.title || 'New chat'}
        </span>
      </nav>
    {/if}

    <div class="titlebar-actions">
      {#if sideChatCount > 0}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={!teamView && store.contextDrawerOpen && store.contextDrawerTab === 'sidechat'}
          aria-label={`Open Side Chats (${sideChatCount})`}
          title={`View ${sideChatCount} side ${sideChatCount === 1 ? 'chat' : 'chats'}`}
          onclick={() => openDrawerTab('sidechat')}
        >
          <MessagesSquare size={13} aria-hidden="true" />
          <span>{sideChatCount} side {sideChatCount === 1 ? 'chat' : 'chats'}</span>
        </button>
      {/if}

      <button
        type="button"
        class="titlebar-team-pill"
        class:active={teamView}
        aria-pressed={teamView}
        aria-label={teamStore.pendingCount > 0
          ? `Team workspace (${teamStore.pendingCount} pending ${teamStore.pendingCount === 1 ? 'suggestion' : 'suggestions'})`
          : 'Team workspace'}
        title={teamView && teamStore.selectedPersona === 'all' ? 'Back to chat' : 'Open Team'}
        onclick={openTeamWorkspace}
      >
        {#if teamStore.pendingCount > 0}
          <span class="team-pill-dot" aria-hidden="true"></span>
        {/if}
        <span>Team{teamStore.pendingCount > 0 ? ` · ${teamStore.pendingCount}` : ''}</span>
      </button>

      {#if showDocsPill}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={docsTabOpen}
          aria-label={docsPillLabel}
          title={docsPillLabel.replace(/^Open /, '')}
          onclick={openDocsPanel}
        >
          <FileText size={13} aria-hidden="true" />
          <span>Docs{docFileCount > 0 ? ` · ${docFileCount}` : ''}</span>
          {#if docOpenCommentCount > 0}
            <span class="docs-pill-count" aria-hidden="true">{docOpenCommentCount}</span>
          {/if}
        </button>
      {/if}

      {#if diffFileCount > 0}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={!teamView && store.contextDrawerOpen && store.contextDrawerTab === 'diff'}
          aria-label={`Open Git Diff (${diffFileCount} changed ${diffFileCount === 1 ? 'file' : 'files'})`}
          title={`View ${diffFileCount} changed ${diffFileCount === 1 ? 'file' : 'files'}`}
          onclick={() => openDrawerTab('diff')}
        >
          <GitBranch size={13} aria-hidden="true" />
          <span>{diffFileCount} {diffFileCount === 1 ? 'file' : 'files'}</span>
        </button>
      {/if}

      {#if pillSwarm}
        <button
          type="button"
          class="titlebar-swarm-pill"
          class:live={pillSwarmLive}
          class:active={!teamView && store.contextDrawerOpen && store.contextDrawerTab === 'swarm'}
          aria-label={`Open Clank: ${pillSwarm.title || pillSwarm.id} (${pillSwarmLive ? 'live' : String(pillSwarm.status)}${pillSwarmActive > 0 ? `, ${pillSwarmActive} active` : ''})`}
          title={pillSwarm.title || 'Clank'}
          onclick={openSwarmPanel}
        >
          <Network size={13} aria-hidden="true" />
          {#if pillSwarmLive}
            <span class="swarm-pill-dot" aria-hidden="true"></span>
          {/if}
          <span>Clank{pillSwarmLive && pillSwarmActive > 0 ? ` · ${pillSwarmActive}` : ''}</span>
        </button>
      {/if}

      <button
        type="button"
        class="titlebar-panel-toggle"
        class:active={!teamView && store.contextDrawerOpen}
        aria-pressed={!teamView && store.contextDrawerOpen}
        aria-label={diffFileCount > 0
          ? `Toggle right panel (${diffFileCount} changed files)`
          : 'Toggle right panel'}
        title="Toggle right panel (Cmd+\)"
        onclick={() => store.toggleContextDrawer()}
      >
        <svg
          width="18"
          height="18"
          viewBox="0 0 20 20"
          fill="none"
          aria-hidden="true"
        >
          <rect
            x="2.25"
            y="3.5"
            width="15.5"
            height="13"
            rx="2.75"
            stroke="currentColor"
            stroke-width="1.5"
          />
          <rect
            x="12.5"
            y="6"
            width="2.5"
            height="8"
            rx="1"
            fill="currentColor"
          />
        </svg>
      </button>
    </div>
  </header>

  {#if store.initError}
    <div class="init-error-strip" role="alert">
      <CircleAlert size={14} aria-hidden="true" />
      <p class="init-error-text">
        <strong>Connection error:</strong>
        <span>{store.initError}</span>
      </p>
      <button type="button" class="btn btn-danger init-retry-btn" onclick={() => void store.retryInit()}>
        Retry
      </button>
    </div>
  {/if}

  <main class="shell" bind:this={shellEl}>
    <Sidebar collapsed={sidebarCollapsed} onToggleCollapsed={toggleSidebar} />

    {#if !sidebarCollapsed}
    <ResizeHandle
      label="Resize sidebar"
      side="left"
      value={store.sidebarWidth}
      min={SIDEBAR_MIN_WIDTH}
      max={SIDEBAR_MAX_WIDTH}
      defaultValue={SIDEBAR_DEFAULT_WIDTH}
      getEffectiveMax={() => {
        const containerW = shellEl?.clientWidth ?? window.innerWidth;
        const drawerReserve = store.contextDrawerOpen
          ? Math.min(store.contextDrawerWidth, DRAWER_MIN_WIDTH)
          : 0;
        return Math.min(
          SIDEBAR_MAX_WIDTH,
          Math.max(SIDEBAR_MIN_WIDTH, containerW - MIN_MAIN_WIDTH - drawerReserve)
        );
      }}
      insetTop={6}
      insetBottom={12}
      onChange={(w) => store.setSidebarWidth(w, false)}
      onCommit={(w) => store.setSidebarWidth(w, true)}
    />
    {/if}

    <div class="workspace-main">
      {#if teamView}
        <TeamPanel variant="full" />
      {:else}
        <ChatView />
      {/if}

      <div class="toast-stack">
        <div class="toast-region" role="status" aria-live="polite" aria-label="Notifications">
          {#each politeToasts as toast (toast.id)}
            {@render toastCard(toast)}
          {/each}
        </div>
        <div class="toast-region" role="alert" aria-label="Error notifications">
          {#each errorToasts as toast (toast.id)}
            {@render toastCard(toast)}
          {/each}
        </div>
      </div>
    </div>
  </main>
</div>

{#if store.settingsOpen}
  {#await import('./lib/components/SettingsModal.svelte') then { default: SettingsModal }}
    <SettingsModal />
  {/await}
{/if}

{#if store.projectModalOpen}
  {#await import('./lib/components/ProjectModal.svelte') then { default: ProjectModal }}
    <ProjectModal />
  {/await}
{/if}

{#if store.searchOpen}
  {#await import('./lib/components/SearchModal.svelte') then { default: SearchModal }}
    <SearchModal />
  {/await}
{/if}

{#if store.handoffModalOpen}
  {#await import('./lib/components/HandoffModal.svelte') then { default: HandoffModal }}
    <HandoffModal />
  {/await}
{/if}

{#if store.lightboxAttachment}
  {#await import('./lib/components/ImageLightbox.svelte') then { default: ImageLightbox }}
    <ImageLightbox />
  {/await}
{/if}

{#snippet toastCard(toast: Toast)}
  <div
    class="toast toast-{toast.variant}"
    role="group"
    aria-label={toast.variant === 'error' ? 'Error' : toast.variant === 'success' ? 'Success' : 'Notice'}
    onmouseenter={() => pauseToastOnHover(toast.id)}
    onmouseleave={(e) => resumeToastOnLeave(toast.id, e.currentTarget)}
    onfocusin={() => store.pauseToast(toast.id)}
    onfocusout={(e) => resumeToastOnBlur(toast.id, e)}
  >
    <span class="toast-icon" aria-hidden="true">
      {#if toast.variant === 'error'}
        <CircleAlert size={15} />
      {:else if toast.variant === 'success'}
        <CircleCheck size={15} />
      {:else}
        <Info size={15} />
      {/if}
    </span>
    <span class="toast-message">{toast.message}</span>
    {#if toast.actionLabel}
      <button type="button" class="toast-action" onclick={() => store.runToastAction(toast.id)}>
        {toast.actionLabel}
      </button>
    {/if}
    <button
      type="button"
      class="toast-dismiss"
      aria-label="Dismiss notification"
      onclick={() => store.dismissToast(toast.id)}
    >
      <X size={13} aria-hidden="true" />
    </button>
  </div>
{/snippet}

<style>
  .app-frame {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  .app-titlebar {
    position: relative;
    height: 44px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 12px 0 16px;
    background: var(--bg-sidebar);
    user-select: none;
    -webkit-app-region: drag;
  }

  .app-titlebar.mac-inset {
    padding-left: 88px;
  }

  .app-titlebar-brand-wrap {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .app-titlebar-icon {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    object-fit: cover;
    box-shadow: 0 0 0 1px var(--border-subtle);
  }

  .app-titlebar-brand {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-strong);
    letter-spacing: -0.02em;
  }

  .titlebar-breadcrumb {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    max-width: min(46%, 520px);
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 12.5px;
    color: var(--text-secondary);
    pointer-events: none;
  }

  .crumb-project {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 45%;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .crumb-project-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
  }

  .crumb-sep {
    flex: none;
    color: var(--text-muted);
  }

  .crumb-chat {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
    color: var(--text-primary);
  }

  .titlebar-actions {
    -webkit-app-region: no-drag;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .titlebar-team-pill {
    height: 24px;
    padding: 0 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    font-variant-numeric: tabular-nums;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .titlebar-team-pill:hover,
  .titlebar-team-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .titlebar-team-pill:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .team-pill-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent-color);
  }

  .titlebar-diff-pill {
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .titlebar-diff-pill:hover,
  .titlebar-diff-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .docs-pill-count {
    min-width: 15px;
    height: 15px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--accent-color);
    color: var(--text-on-accent);
    font-size: 9.5px;
    font-weight: 600;
    line-height: 15px;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }

  .titlebar-swarm-pill {
    height: 24px;
    padding: 0 9px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    font-variant-numeric: tabular-nums;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .titlebar-swarm-pill.live {
    border-color: var(--success-border);
    color: var(--text-primary);
  }

  .titlebar-swarm-pill:hover,
  .titlebar-swarm-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
  }

  .titlebar-swarm-pill:focus-visible,
  .titlebar-diff-pill:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .swarm-pill-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--success);
    box-shadow: 0 0 0 0 var(--success-border);
    animation: swarm-pill-ring 1.8s ease-out infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .swarm-pill-dot {
      animation: none;
    }
  }

  @keyframes swarm-pill-ring {
    0% {
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--success) 55%, transparent);
    }
    80%,
    100% {
      box-shadow: 0 0 0 5px color-mix(in srgb, var(--success) 0%, transparent);
    }
  }

  .titlebar-panel-toggle {
    -webkit-app-region: no-drag;
    width: 30px;
    height: 30px;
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

  .titlebar-panel-toggle:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-strong);
  }

  .titlebar-panel-toggle.active {
    background: var(--bg-selected);
    color: var(--text-strong);
  }

  .titlebar-panel-toggle:focus-visible {
    outline: 2px solid var(--accent-color);
    outline-offset: 1px;
  }

  .shell {
    flex: 1;
    min-height: 0;
    width: 100%;
    display: flex;
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  .workspace-main {
    position: relative;
    flex: 1;
    min-width: 0;
    height: calc(100% - 6px);
    margin: 0 6px 6px 0;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-chat);
    display: flex;
    overflow: hidden;
  }

  .init-error-strip {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 32px;
    margin: 0 6px 6px;
    padding: 4px 6px 4px 12px;
    border-radius: var(--radius-md);
    background: var(--danger-soft);
    border: 1px solid var(--danger-border);
    color: var(--text-primary);
    font-size: 12.5px;
  }

  .init-error-strip > :global(svg) {
    flex: none;
    color: var(--danger);
  }

  .init-error-text {
    flex: 1;
    min-width: 0;
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    line-height: 1.4;
  }

  .init-retry-btn {
    flex: none;
    height: 24px;
    padding: 0 10px;
    font-size: 12px;
  }

  .toast-stack {
    position: absolute;
    right: 16px;
    bottom: 96px;
    z-index: var(--z-toast);
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    max-width: min(380px, calc(100% - 32px));
    pointer-events: none;
  }

  .toast-region {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 8px;
    max-width: 100%;
    padding: 7px 6px 7px 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-left-width: 3px;
    border-radius: var(--radius-md);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.35);
    animation: toast-in 140ms ease-out;
  }

  .toast-info {
    border-left-color: var(--accent-color);
  }

  .toast-success {
    border-color: var(--success-border);
    border-left-color: var(--success);
  }

  .toast-error {
    border-color: var(--danger-border);
    border-left-color: var(--danger);
  }

  .toast-icon {
    flex: none;
    display: inline-flex;
    color: var(--accent-text);
  }

  .toast-success .toast-icon {
    color: var(--success);
  }

  .toast-error .toast-icon {
    color: var(--danger);
  }

  .toast-message {
    flex: 1;
    min-width: 0;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .toast-action {
    flex: none;
    height: 24px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-medium);
    background: var(--bg-surface);
    color: var(--accent-text);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .toast-action:hover {
    background: var(--bg-surface-hover);
  }

  .toast-dismiss {
    flex: none;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .toast-dismiss:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .toast-action:focus-visible,
  .toast-dismiss:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast {
      animation: none;
    }
  }
</style>
