<script lang="ts">
  import { onMount } from 'svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import ChatPane from './lib/components/ChatPane.svelte';
  import ThreadPane from './lib/components/ThreadPane.svelte';
  import InspectorDrawer from './lib/components/InspectorDrawer.svelte';
  import ViewerPane from './lib/components/ViewerPane.svelte';
  import BotSettingsView from './lib/components/BotSettingsView.svelte';
  import ActionCardsView from './lib/components/ActionCardsView.svelte';
  import AllAgentsView from './lib/components/AllAgentsView.svelte';
  import CreateBotModal from './lib/components/CreateBotModal.svelte';
  import CreateThreadModal from './lib/components/CreateThreadModal.svelte';
  import TeamModal from './lib/components/TeamModal.svelte';
  import ProjectModal from './lib/components/ProjectModal.svelte';
  import SearchModal from './lib/components/SearchModal.svelte';
  import ConnectAppsModal from './lib/components/ConnectAppsModal.svelte';
  import SettingsModal from './lib/components/SettingsModal.svelte';
  import DeleteModal from './lib/components/DeleteModal.svelte';
  import VoiceOverlay from './lib/components/VoiceOverlay.svelte';
  import ShortcutsModal from './lib/components/ShortcutsModal.svelte';
  import ImageLightbox from './lib/components/ImageLightbox.svelte';
  import ComputerModal from './lib/components/ComputerModal.svelte';
  import TeachTaskModal from './lib/components/TeachTaskModal.svelte';
  import TeamBotsModal from './lib/components/TeamBotsModal.svelte';
  import ThreadMockup from './lib/components/ThreadMockup.svelte';
  import { store } from './lib/stores/app.svelte';
  import { navHistory, type NavEntry } from './lib/navigation.svelte';

  const isThreadMockup =
    typeof window !== 'undefined' &&
    new URLSearchParams(window.location.search).get('mockup') === 'thread';

  function getCurrentNavEntry(): NavEntry | null {
    if (!store.ready) return null;
    if (store.botSettingsOpen && store.activeBotId) {
      return {
        view: 'bot',
        botId: store.activeBotId,
        botSettingsOpen: true,
        botSettingsTab: store.botSettingsTab,
        botSettingsReturnView: store.botSettingsReturnView
      };
    }
    if (store.activeView === 'action_cards') {
      return { view: 'action_cards' };
    }
    if (store.activeView === 'all_agents') {
      return {
        view: 'all_agents',
        filterBotId: store.allAgentsFilterBotId
      };
    }
    if (store.activeView === 'thread' && store.activeThreadId) {
      return {
        view: 'thread',
        threadId: store.activeThreadId,
        subView: store.threadSubView,
        sideThreadId: (store as any).activeSideThreadId ?? null,
        cardFocusKind: store.cardFocus?.kind ?? null,
        cardFocusId: store.cardFocus?.id ?? null,
        cardFocusScope: store.cardFocus?.scope ?? 'thread',
        cardReturnView: store.cardFocus?.returnView ?? 'thread'
      };
    }
    if (store.activeBotId) {
      return {
        view: 'bot',
        botId: store.activeBotId,
        botSettingsOpen: store.botSettingsOpen,
        botSettingsTab: store.botSettingsTab,
        botSettingsReturnView: store.botSettingsReturnView
      };
    }
    return null;
  }

  async function applyNavEntry(entry: NavEntry): Promise<void> {
    if (entry.view === 'action_cards') {
      store.botSettingsOpen = false;
      store.openActionCards();
      return;
    }
    if (entry.view === 'all_agents') {
      store.botSettingsOpen = false;
      store.openAllAgents(entry.filterBotId ?? null);
      return;
    }
    if (entry.view === 'bot') {
      if (entry.botSettingsOpen) {
        await store.openBotSettingsFrom(entry.botId, entry.botSettingsReturnView ?? 'bot');
        store.botSettingsTab = entry.botSettingsTab;
      } else {
        if (store.activeView !== 'bot' || store.activeBotId !== entry.botId) {
          await store.selectBot(entry.botId);
        }
        store.botSettingsTab = entry.botSettingsTab;
        store.botSettingsOpen = false;
      }
    } else if (entry.view === 'thread') {
      store.botSettingsOpen = false;
      if (store.activeView !== 'thread' || store.activeThreadId !== entry.threadId) {
        await store.selectThread(entry.threadId);
      }
      if (entry.subView === 'card_focus' && entry.cardFocusKind && entry.cardFocusId) {
        await store.openCardFocus({
          kind: entry.cardFocusKind,
          id: entry.cardFocusId,
          threadId: entry.threadId,
          scope: entry.cardFocusScope ?? 'thread',
          returnView: entry.cardReturnView ?? 'thread',
          sideThreadId: entry.sideThreadId
        });
      } else if (entry.subView === 'agents_chat') {
        await store.openAgentsChat(entry.threadId);
      } else if (entry.subView === 'decisions') {
        await store.openThreadDecisions(entry.threadId);
      } else if (entry.subView === 'pr_guide') {
        await store.openThreadPrGuide(entry.threadId);
      } else {
        store.resetThreadToChat();
        if (entry.sideThreadId && typeof (store as any).openSideThread === 'function') {
          await (store as any).openSideThread(entry.sideThreadId);
        } else if (!entry.sideThreadId && typeof (store as any).closeSideThread === 'function') {
          (store as any).closeSideThread();
        }
      }
    }
  }

  function handleNavBack() {
    void navHistory.back(applyNavEntry);
  }

  function handleNavForward() {
    void navHistory.forward(applyNavEntry);
  }

  onMount(() => {
    if (isThreadMockup) return;
    store.init();
    const pollTimer = setInterval(() => {
      store.pollUpdates();
    }, 15000);
    const detachNav = navHistory.attachListeners((dir) => {
      if (dir === 'back') {
        void navHistory.back(applyNavEntry);
      } else {
        void navHistory.forward(applyNavEntry);
      }
    });
    const detachViewerUrl = window.clankers?.onViewerOpenUrl?.((url) => {
      store.openUrlInViewer(url);
    });
    return () => {
      clearInterval(pollTimer);
      detachNav();
      detachViewerUrl?.();
    };
  });

  $effect(() => {
    const entry = getCurrentNavEntry();
    if (entry) {
      navHistory.record(entry);
    }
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
      } else if (k === 'n' && e.shiftKey) {
        e.preventDefault();
        store.openCreateThread();
      } else if (k === 'n') {
        e.preventDefault();
        store.createBotOpen = true;
      } else if (k === 'd') {
        e.preventDefault();
        store.triggerDictation();
      } else if (k === 't') {
        e.preventDefault();
        store.teamBotsOpen = true;
      } else if (k === ',') {
        e.preventDefault();
        store.settingsOpen = true;
      } else if (k === 'i') {
        e.preventDefault();
        if (store.activeView === 'thread') {
          store.threadInfoOpen = !store.threadInfoOpen;
        } else {
          store.inspectorOpen = !store.inspectorOpen;
        }
      } else if (k === 'e') {
        e.preventDefault();
        store.toggleViewer();
      }
    } else if (e.key === 'Escape') {
      if (e.defaultPrevented) return;
      if (store.lightboxAttachment) store.lightboxAttachment = null;
      else if (store.deleteTarget) store.deleteTarget = null;
      else if (store.deleteThreadTarget) store.deleteThreadTarget = null;
      else if (store.computerModalOpen) store.computerModalOpen = false;
      else if (store.teachTaskOpen) store.teachTaskOpen = false;
      else if (store.teamBotsOpen) store.teamBotsOpen = false;
      else if (store.voiceOverlayOpen) store.voiceOverlayOpen = false;
      else if (store.shortcutsOpen) store.shortcutsOpen = false;
      else if (store.projectModalOpen) {
        store.projectModalOpen = false;
        store.editingProject = null;
      } else if (store.teamModalOpen) {
        store.teamModalOpen = false;
        store.editingTeam = null;
      } else if (store.createThreadOpen) {
        if (!store.createThreadSubmitting) store.closeCreateThread();
      } else if (store.createBotOpen) {
        if (!store.createBotSubmitting) store.createBotOpen = false;
      }
      else if (store.searchOpen) store.searchOpen = false;
      else if (store.connectAppsOpen) store.connectAppsOpen = false;
      else if (store.settingsOpen) store.settingsOpen = false;
      else if (store.botSettingsOpen) store.closeBotSettings();
      else if (store.activeView === 'thread' && store.threadSubView !== 'chat') store.exitThreadSubView();
      else if (store.activeView === 'thread' && store.activeDecisionThread) store.closeDecisionSubChat();
      else if (store.activeView === 'thread' && store.activeSideThread) store.closeSideThread();
      else if (store.viewerMaximized) store.viewerMaximized = false;
      else if (store.viewerOpen) store.closeViewer();
      else if (store.threadInfoOpen) store.threadInfoOpen = false;
      else if (store.inspectorOpen) store.inspectorOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

{#if isThreadMockup}
  <ThreadMockup />
{:else}
<main class="shell" class:viewer-max={store.viewerOpen && store.viewerMaximized}>
  <Sidebar onNavBack={handleNavBack} onNavForward={handleNavForward} />

  <div class="workspace-main">
    {#if store.botSettingsOpen}
      <BotSettingsView />
    {:else if store.activeView === 'action_cards'}
      <ActionCardsView />
    {:else if store.activeView === 'all_agents'}
      <AllAgentsView />
    {:else if store.activeView === 'thread'}
      <ThreadPane />
    {:else}
      <ChatPane />
      {#if store.inspectorOpen}
        <InspectorDrawer />
      {/if}
    {/if}
  </div>

  {#if store.viewerOpen && !store.botSettingsOpen}
    <ViewerPane />
  {/if}
</main>

{#if store.createBotOpen}
  <CreateBotModal />
{/if}

{#if store.createThreadOpen}
  <CreateThreadModal />
{/if}

{#if store.teamModalOpen}
  <TeamModal />
{/if}

{#if store.projectModalOpen}
  <ProjectModal />
{/if}

{#if store.searchOpen}
  <SearchModal />
{/if}

{#if store.connectAppsOpen}
  <ConnectAppsModal />
{/if}

{#if store.settingsOpen}
  <SettingsModal />
{/if}

{#if store.deleteTarget || store.deleteThreadTarget}
  <DeleteModal />
{/if}

{#if store.voiceOverlayOpen}
  <VoiceOverlay />
{/if}

{#if store.shortcutsOpen}
  <ShortcutsModal />
{/if}

{#if store.lightboxAttachment}
  <ImageLightbox />
{/if}

{#if store.computerModalOpen}
  <ComputerModal />
{/if}

{#if store.teachTaskOpen}
  <TeachTaskModal />
{/if}

{#if store.teamBotsOpen}
  <TeamBotsModal />
{/if}

{#if store.initError}
  <div class="init-error-banner" role="alert">
    <div class="init-error-text">
      <strong>Connection error:</strong>
      <span>{store.initError}</span>
    </div>
    <button type="button" class="init-retry-btn" onclick={() => store.retryInit()}>
      Retry
    </button>
  </div>
{/if}

{#if store.toastText}
  <div class="toast">{store.toastText}</div>
{/if}
{/if}

<style>
  .shell {
    width: 100%;
    height: 100%;
    display: flex;
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  .workspace-main {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    overflow: hidden;
  }

  .shell.viewer-max .workspace-main {
    display: none;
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
    animation: fade-in 0.12s ease-out;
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
    background: var(--danger);
    color: #ffffff;
    font-size: 12.5px;
    font-weight: 600;
    transition: opacity 0.12s ease;
  }

  .init-retry-btn:hover {
    opacity: 0.9;
  }

  .toast {
    position: fixed;
    bottom: 92px;
    left: 50%;
    transform: translateX(-50%);
    background: var(--bg-elevated, rgba(29, 29, 31, 0.94));
    backdrop-filter: blur(14px);
    border: 1px solid var(--border-medium);
    color: var(--text-strong);
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 13px;
    font-weight: 500;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
    z-index: 500;
    pointer-events: none;
    animation: fade-in 0.12s ease-out;
  }
</style>
