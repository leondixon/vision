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

  let shellEl = $state<HTMLElement | null>(null);

  const isMacElectron =
    typeof window !== 'undefined' &&
    Boolean(window.clankers?.isElectron && window.clankers?.platform === 'darwin');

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
    padding: 0 16px;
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
