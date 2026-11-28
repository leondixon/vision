<script lang="ts">
  import { onMount } from 'svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import ChatPane from './lib/components/ChatPane.svelte';
  import InspectorDrawer from './lib/components/InspectorDrawer.svelte';
  import BotSettingsView from './lib/components/BotSettingsView.svelte';
  import CreateBotModal from './lib/components/CreateBotModal.svelte';
  import SearchModal from './lib/components/SearchModal.svelte';
  import ConnectAppsModal from './lib/components/ConnectAppsModal.svelte';
  import SettingsModal from './lib/components/SettingsModal.svelte';
  import DeleteModal from './lib/components/DeleteModal.svelte';
  import VoiceOverlay from './lib/components/VoiceOverlay.svelte';
  import ShortcutsModal from './lib/components/ShortcutsModal.svelte';
  import ImageLightbox from './lib/components/ImageLightbox.svelte';
  import { store } from './lib/stores/app.svelte';

  onMount(() => {
    store.init();
  });

  function handleGlobalKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey) {
      const k = e.key.toLowerCase();
      if (k === 'k') {
        e.preventDefault();
        store.searchOpen = !store.searchOpen;
      } else if (k === 'n') {
        e.preventDefault();
        store.createBotOpen = true;
      } else if (k === ',') {
        e.preventDefault();
        store.settingsOpen = true;
      } else if (k === 'i') {
        e.preventDefault();
        store.inspectorOpen = !store.inspectorOpen;
      }
    } else if (e.key === 'Escape') {
      if (store.lightboxAttachment) store.lightboxAttachment = null;
      else if (store.deleteTarget) store.deleteTarget = null;
      else if (store.voiceOverlayOpen) store.voiceOverlayOpen = false;
      else if (store.shortcutsOpen) store.shortcutsOpen = false;
      else if (store.createBotOpen) store.createBotOpen = false;
      else if (store.searchOpen) store.searchOpen = false;
      else if (store.connectAppsOpen) store.connectAppsOpen = false;
      else if (store.settingsOpen) store.settingsOpen = false;
      else if (store.botSettingsOpen) store.botSettingsOpen = false;
      else if (store.inspectorOpen) store.inspectorOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<main class="shell">
  <Sidebar />

  {#if store.botSettingsOpen}
    <BotSettingsView />
  {:else}
    <ChatPane />
    {#if store.inspectorOpen}
      <InspectorDrawer />
    {/if}
  {/if}
</main>

{#if store.createBotOpen}
  <CreateBotModal />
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

{#if store.deleteTarget}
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

{#if store.toastText}
  <div class="toast">{store.toastText}</div>
{/if}

<style>
  .shell {
    width: 100%;
    height: 100%;
    display: flex;
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  .toast {
    position: fixed;
    bottom: 24px;
    left: 50%;
    transform: translateX(-50%);
    background: #28282b;
    border: 1px solid rgba(255, 255, 255, 0.12);
    color: #f5f5f5;
    padding: 8px 16px;
    border-radius: 999px;
    font-size: 13px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    z-index: 500;
    animation: fade-in 0.12s ease-out;
  }
</style>
