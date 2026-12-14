<script lang="ts">
  import { onMount } from 'svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import ChatView from './lib/components/ChatView.svelte';
  import ResizeHandle from './lib/components/ResizeHandle.svelte';
  import {
    DRAWER_MIN_WIDTH,
    MIN_MAIN_WIDTH,
    SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MAX_WIDTH,
    SIDEBAR_MIN_WIDTH
  } from './lib/panelResize';
  import { store } from './lib/stores/app.svelte';
  import { swarmStore } from './lib/stores/swarm.svelte';
  import { teamStore } from './lib/stores/team.svelte';

  let shellEl = $state<HTMLElement | null>(null);

  const isMacElectron =
    typeof window !== 'undefined' &&
    Boolean(window.clankers?.isElectron && window.clankers?.platform === 'darwin');
  const diffFileCount = $derived(store.activeGitDiff?.files?.length ?? 0);
  const sideChatCount = $derived(store.activeChatSideChats.length);
  /** Swarm to surface in the titlebar: strictly the clank linked to the active chat. */
  const pillSwarm = $derived(swarmStore.linkedSwarmForChat(store.activeChatId));
  const pillSwarmLive = $derived(pillSwarm?.status === 'live');
  const pillSwarmActive = $derived(pillSwarm?.active_members ?? 0);

  function openSwarmPanel() {
    if (pillSwarm && pillSwarm.id !== swarmStore.selectedSwarmId) {
      void swarmStore.selectSwarm(pillSwarm.id);
    }
    store.contextDrawerTab = 'swarm';
    store.contextDrawerOpen = true;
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
    store.persistUiState();
  });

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
      if (k === 'k') {
        e.preventDefault();
        store.searchOpen = !store.searchOpen;
      } else if (k === 'n') {
        e.preventDefault();
        store.newChat();
      } else if (k === ',') {
        e.preventDefault();
        store.settingsOpen = !store.settingsOpen;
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
      else if (store.contextDrawerOpen) store.contextDrawerOpen = false;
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
    <span class="app-titlebar-brand">Clankers</span>

    <div class="titlebar-actions">
      {#if sideChatCount > 0}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={store.contextDrawerOpen && store.contextDrawerTab === 'sidechat'}
          aria-label={`Open Side Chats (${sideChatCount})`}
          title={`View ${sideChatCount} side ${sideChatCount === 1 ? 'chat' : 'chats'}`}
          onclick={() => {
            store.contextDrawerTab = 'sidechat';
            store.contextDrawerOpen = true;
          }}
        >
          <span>{sideChatCount} side {sideChatCount === 1 ? 'chat' : 'chats'}</span>
        </button>
      {/if}

      <button
        type="button"
        class="titlebar-team-pill"
        class:active={store.contextDrawerOpen && store.contextDrawerTab === 'team'}
        aria-label={teamStore.pendingCount > 0
          ? `Open Team chat (${teamStore.pendingCount} pending ${teamStore.pendingCount === 1 ? 'suggestion' : 'suggestions'})`
          : 'Open Team chat'}
        title="Open Team chat"
        onclick={() => {
          if (store.contextDrawerOpen && store.contextDrawerTab === 'team') {
            store.contextDrawerOpen = false;
          } else {
            store.contextDrawerTab = 'team';
            store.contextDrawerOpen = true;
          }
        }}
      >
        {#if teamStore.pendingCount > 0}
          <span class="team-pill-dot" aria-hidden="true"></span>
        {/if}
        <span>Team{teamStore.pendingCount > 0 ? ` · ${teamStore.pendingCount}` : ''}</span>
      </button>

      {#if diffFileCount > 0}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={store.contextDrawerOpen && store.contextDrawerTab === 'diff'}
          aria-label={`Open Git Diff (${diffFileCount} changed ${diffFileCount === 1 ? 'file' : 'files'})`}
          title={`View ${diffFileCount} changed ${diffFileCount === 1 ? 'file' : 'files'}`}
          onclick={() => {
            store.contextDrawerTab = 'diff';
            store.contextDrawerOpen = true;
          }}
        >
          <span>{diffFileCount} {diffFileCount === 1 ? 'file' : 'files'}</span>
        </button>
      {/if}

      {#if pillSwarm}
        <button
          type="button"
          class="titlebar-swarm-pill"
          class:live={pillSwarmLive}
          class:active={store.contextDrawerOpen && store.contextDrawerTab === 'swarm'}
          aria-label={`Open Clank: ${pillSwarm.title || pillSwarm.id} (${pillSwarmLive ? 'live' : String(pillSwarm.status)}${pillSwarmActive > 0 ? `, ${pillSwarmActive} active` : ''})`}
          title={pillSwarm.title || 'Clank'}
          onclick={openSwarmPanel}
        >
          {#if pillSwarmLive}
            <span class="swarm-pill-dot" aria-hidden="true"></span>
          {/if}
          <span>Clank{pillSwarmLive && pillSwarmActive > 0 ? ` · ${pillSwarmActive}` : ''}</span>
        </button>
      {/if}

      <button
        type="button"
        class="titlebar-panel-toggle"
        class:active={store.contextDrawerOpen}
        aria-pressed={store.contextDrawerOpen}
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

  <main class="shell" bind:this={shellEl}>
    <Sidebar />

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

    <div class="workspace-main">
      <ChatView />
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

{#if store.initError}
  <div class="init-error-banner" role="alert">
    <div class="init-error-text">
      <strong>Connection error:</strong>
      <span>{store.initError}</span>
    </div>
    <button type="button" class="init-retry-btn" onclick={() => void store.retryInit()}>
      Retry
    </button>
  </div>
{/if}

{#if store.toastText}
  <div class="toast" role="status" aria-live="polite">{store.toastText}</div>
{/if}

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

  .app-titlebar-brand {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-strong);
    letter-spacing: -0.02em;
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
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
  }

  .titlebar-diff-pill:hover,
  .titlebar-diff-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-color);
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
    border-color: rgba(63, 185, 80, 0.32);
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
    background: #3fb950;
    box-shadow: 0 0 0 0 rgba(63, 185, 80, 0.5);
    animation: swarm-pill-ring 1.8s ease-out infinite;
  }

  @media (prefers-reduced-motion: reduce) {
    .swarm-pill-dot {
      animation: none;
    }
  }

  @keyframes swarm-pill-ring {
    0% {
      box-shadow: 0 0 0 0 rgba(63, 185, 80, 0.55);
    }
    80%,
    100% {
      box-shadow: 0 0 0 5px rgba(63, 185, 80, 0);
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

  .init-error-banner {
    position: fixed;
    top: 14px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: min(560px, calc(100vw - 32px));
    background: #2b1719;
    border: 1px solid rgba(229, 57, 69, 0.45);
    color: #ffe4e6;
    padding: 10px 14px;
    border-radius: 12px;
    font-size: 13px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    z-index: 600;
  }

  .init-error-text {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    line-height: 1.4;
  }

  .init-retry-btn {
    flex-shrink: 0;
    padding: 5px 12px;
    border-radius: 8px;
    border: none;
    background: var(--danger);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .toast {
    position: fixed;
    bottom: 84px;
    left: 50%;
    transform: translateX(-50%);
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
    z-index: 500;
    pointer-events: none;
  }
</style>
