<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import ChatView from './lib/components/ChatView.svelte';
  import TeamPanel from './lib/components/TeamPanel.svelte';
  import ResizeHandle from './lib/components/ResizeHandle.svelte';
  import SwarmPanel from './lib/components/swarm/SwarmPanel.svelte';
  import TerminalPanel from './lib/components/TerminalPanel.svelte';
  import AppTitlebar from './lib/components/shell/AppTitlebar.svelte';
  import ConnectionBanners from './lib/components/shell/ConnectionBanners.svelte';
  import TitlebarActions from './lib/components/shell/TitlebarActions.svelte';
  import TitlebarBreadcrumb from './lib/components/shell/TitlebarBreadcrumb.svelte';
  import ToastStack from './lib/components/shell/ToastStack.svelte';
  import WorkspaceHeaderBar from './lib/components/shell/WorkspaceHeaderBar.svelte';
  import { TRANSCRIPT_MODE_LABELS, isElectron, isMac } from './lib/components/shell/platform';
  import { hasEscapeLayers } from './lib/escapeStack';
  import { buildUnifiedModelFamilies, resolveModelForEffort } from './lib/models';
  import { describeShortcutAction, resolveModelFamilyForShortcut } from './lib/shortcuts';
  import type { MenuCommand } from './lib/types';
  import {
    DRAWER_MIN_WIDTH,
    MIN_MAIN_WIDTH,
    computeSplitLayout,
    SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MIN_WIDTH
  } from './lib/panelResize';
  import { store } from './lib/stores/app.svelte';
  import { shortcutsStore } from './lib/stores/shortcuts.svelte';
  import { swarmStore, type SwarmAlert } from './lib/stores/swarm.svelte';
  import { teamStore } from './lib/stores/team.svelte';
  import { terminalStore } from './lib/stores/terminal.svelte';

  const SIDEBAR_COLLAPSED_KEY = 'clankers.sidebarCollapsed';
  /** Below this shell width the right drawer floats over the chat instead of squeezing it. */
  const DRAWER_OVERLAY_BELOW = 1000;
  /** Below this shell width the sidebar auto-collapses to its rail. */
  const SIDEBAR_AUTO_COLLAPSE_BELOW = 860;
  /** Matches --dur-slow plus a frame of slack; the grid transition is only enabled this long. */
  const SIDEBAR_ANIM_MS = 320;
  /** Slightly longer than Modal's exit fallback (160ms) so its exit animation can finish. */
  const MODAL_EXIT_LINGER_MS = 200;
  const SIDEBAR_RAIL_WIDTH = 52;

  /** Menu commands plus extra palette-only commands dispatched as `clankers:command`. */
  type ShellCommand =
    | MenuCommand
    | 'toggle-theme'
    | 'view-team'
    | 'view-clanks'
    | 'cycle-transcript-detail'
    | 'side-chat';

  let shellEl = $state<HTMLElement | null>(null);
  let mainEl = $state<HTMLElement | null>(null);
  let sidebarCollapsed = $state(readSidebarCollapsed());
  let sidebarAutoCollapsed = false;
  let shellWidth = $state(typeof window !== 'undefined' ? window.innerWidth : 1280);
  const drawerOverlay = $derived(shellWidth < DRAWER_OVERLAY_BELOW);
  // Manually expanding the sidebar in a narrow window floats it over the chat instead of docking it.
  const sidebarOverlay = $derived(!sidebarCollapsed && shellWidth < SIDEBAR_AUTO_COLLAPSE_BELOW);
  let sidebarAnimating = $state(false);

  // Only animate the grid track on collapse/expand, never on drag/keyboard resize or window re-clamps.
  let prevSidebarCollapsed = untrack(() => sidebarCollapsed);
  $effect(() => {
    const collapsed = sidebarCollapsed;
    if (collapsed === prevSidebarCollapsed) return;
    prevSidebarCollapsed = collapsed;
    sidebarAnimating = true;
    const timer = setTimeout(() => (sidebarAnimating = false), SIDEBAR_ANIM_MS);
    return () => clearTimeout(timer);
  });

  /** Keeps a lazily-imported modal mounted briefly after it closes so Modal can play its exit. */
  function lingerAfterClose(isOpen: () => boolean) {
    let mounted = $state(untrack(isOpen));
    $effect(() => {
      if (isOpen()) {
        mounted = true;
        return;
      }
      const timer = setTimeout(() => (mounted = false), MODAL_EXIT_LINGER_MS);
      return () => clearTimeout(timer);
    });
    return {
      get mounted() {
        return mounted;
      }
    };
  }

  const settingsModal = lingerAfterClose(() => store.settingsOpen);
  const projectModal = lingerAfterClose(() => store.projectModalOpen);
  const handoffModal = lingerAfterClose(() => store.handoffModalOpen);
  const setupModal = lingerAfterClose(() => store.setupOpen);

  function readSidebarCollapsed(): boolean {
    try {
      return localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1';
    } catch {
      return false;
    }
  }

  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    // A narrow window only floats the sidebar transiently: keep the desktop preference and the
    // auto-collapse flag so widening restores the docked layout the user chose.
    if (shellWidth < SIDEBAR_AUTO_COLLAPSE_BELOW) return;
    sidebarAutoCollapsed = false;
    try {
      localStorage.setItem(SIDEBAR_COLLAPSED_KEY, sidebarCollapsed ? '1' : '0');
    } catch {
      // Storage can be unavailable (private mode); the toggle still works for this session.
    }
  }

  const teamView = $derived(store.workspaceView === 'team');

  /** Clank expanded into the full workspace (chat workspace only; Team view wins). */
  let clankWorkspaceId = $state<string | null>(null);
  let clankAnchorChatId: string | null = null;
  const clankView = $derived(clankWorkspaceId !== null && !teamView);
  const terminalView = $derived(terminalStore.fullscreen && !teamView && !clankView);
  const clankWorkspaceMeta = $derived(
    clankWorkspaceId ? (swarmStore.allSwarms.find((s) => s.id === clankWorkspaceId) ?? null) : null
  );

  const sideChatCount = $derived(store.activeChatSideChats.length);
  const chatWorkspaceActive = $derived(!teamView && !clankView && !terminalView);
  const sideChatTabOpen = $derived(
    chatWorkspaceActive && store.contextDrawerOpen && store.contextDrawerTab === 'sidechat'
  );
  const splitOpen = $derived(chatWorkspaceActive && Boolean(store.splitChatId));
  const drawerOpenInChat = $derived(!teamView && !clankView && !terminalView && store.contextDrawerOpen);
  const splitLayout = $derived(
    computeSplitLayout(
      shellWidth - (sidebarCollapsed || sidebarOverlay ? SIDEBAR_RAIL_WIDTH : store.sidebarWidth),
      drawerOpenInChat && !drawerOverlay ? store.contextDrawerWidth : 0
    )
  );
  const splitStacked = $derived(splitLayout.stacked);
  /** Swarm to surface in the titlebar: strictly the clank linked to the active chat. */
  const pillSwarm = $derived(swarmStore.linkedSwarmForChat(store.activeChatId));

  function openDocsPanel() {
    clankWorkspaceId = null;
    terminalStore.fullscreen = false;
    store.showChatWorkspace();
    store.openContextDrawer('docs');
  }

  /** Drawer controls belong to the chat workspace; using them from Team / Clank switches back first. */
  function openDrawerTab(tab: 'sidechat' | 'diff' | 'swarm' | 'terminal') {
    clankWorkspaceId = null;
    terminalStore.fullscreen = false;
    store.showChatWorkspace();
    store.contextDrawerTab = tab;
    store.contextDrawerOpen = true;
  }

  async function startSideChat() {
    clankWorkspaceId = null;
    terminalStore.fullscreen = false;
    store.showChatWorkspace();
    const started = await store.startEmptySideChat();
    if (!started) store.showToast('Open a chat to start a side chat');
  }

  function handleSideChatPill() {
    if (sideChatCount === 0) {
      void startSideChat();
      return;
    }
    if (sideChatTabOpen) store.contextDrawerOpen = false;
    else openDrawerTab('sidechat');
  }

  function cycleTranscriptDetail() {
    const mode = store.cycleTranscriptDetailMode();
    store.showToast(`Transcript detail: ${TRANSCRIPT_MODE_LABELS[mode]}`);
  }

  function openSwarmPanel() {
    if (pillSwarm && pillSwarm.id !== swarmStore.selectedSwarmId) {
      void swarmStore.selectSwarm(pillSwarm.id);
    }
    openDrawerTab('swarm');
  }

  async function openClankWorkspace(swarmId: string) {
    if (store.workspaceView !== 'chat') store.showChatWorkspace();
    clankAnchorChatId = store.activeChatId;
    clankWorkspaceId = swarmId;
    await swarmStore.selectAnySwarm(swarmId);
  }

  function closeClankWorkspace() {
    clankWorkspaceId = null;
  }

  async function collapseClankToDrawer() {
    const meta = clankWorkspaceMeta;
    clankWorkspaceId = null;
    if (meta?.chat_id && meta.chat_id !== store.activeChatId) {
      await store.selectChat(meta.chat_id);
      await swarmStore.selectSwarm(meta.id);
    }
    openDrawerTab('swarm');
  }

  /** Like Bots view: from the expanded clank or fullscreen terminal the drawer isn't visible, so this always opens it. */
  function toggleRightPanel() {
    const opening = clankView || teamView || terminalView || !store.contextDrawerOpen;
    if (opening) {
      const mainWidth =
        mainEl?.clientWidth ??
        shellWidth - (sidebarCollapsed || sidebarOverlay ? SIDEBAR_RAIL_WIDTH : store.sidebarWidth);
      store.setContextDrawerWidth(Math.round(mainWidth / 2), false);
    }
    if (clankView || terminalView) {
      clankWorkspaceId = null;
      terminalStore.fullscreen = false;
      store.openContextDrawer();
      return;
    }
    store.toggleContextDrawer();
  }

  function toggleClankExpanded() {
    if (clankView) {
      void collapseClankToDrawer();
      return;
    }
    const id = swarmStore.selectedSwarmId ?? pillSwarm?.id;
    if (id) void openClankWorkspace(id);
  }

  // Picking another chat (or leaving the chat workspace) exits the expanded clank.
  $effect(() => {
    const chatId = store.activeChatId;
    const view = store.workspaceView;
    untrack(() => {
      if (clankWorkspaceId && (chatId !== clankAnchorChatId || view !== 'chat')) {
        clankWorkspaceId = null;
      }
    });
  });

  // Opening a chat beside (e.g. from the sidebar) must leave the expanded clank so the split shows.
  $effect(() => {
    if (!store.splitChatId) return;
    untrack(() => {
      if (clankWorkspaceId) clankWorkspaceId = null;
    });
  });

  // Opening a file link exits the expanded clank workspace so the file viewer drawer is visible.
  let lastDocOpenSeq = 0;
  $effect(() => {
    const seq = store.docOpenSeq;
    if (seq === lastDocOpenSeq) return;
    lastDocOpenSeq = seq;
    untrack(() => {
      if (clankWorkspaceId) clankWorkspaceId = null;
    });
  });

  async function viewSwarmAttention(swarmId: string) {
    const meta = swarmStore.allSwarms.find((s) => s.id === swarmId);
    if (meta?.chat_id && meta.chat_id === store.activeChatId && !clankView) {
      await swarmStore.selectSwarm(swarmId);
      openDrawerTab('swarm');
    } else {
      await openClankWorkspace(swarmId);
    }
    swarmStore.openMembers('attention');
  }

  function viewFirstAttention() {
    const target = swarmStore.allSwarms.find((s) => swarmStore.attentionCountForSwarm(s.id) > 0);
    if (target) void viewSwarmAttention(target.id);
  }

  function describeAlert(alert: SwarmAlert): string {
    const meta = swarmStore.allSwarms.find((s) => s.id === alert.swarm_id);
    const clank = meta?.title || 'Clank';
    if (alert.kind === 'stall') return `${clank}: @${alert.target} stalled — ${alert.reason}`;
    return `${clank}: @${alert.member} hit quota (${alert.pool})`;
  }

  onMount(() => {
    void store.init();
    void terminalStore.refresh();
    const offAlert = swarmStore.onAlert((alert) => {
      store.showToast(describeAlert(alert), {
        variant: 'error',
        actionLabel: 'View',
        onAction: () => void viewSwarmAttention(alert.swarm_id)
      });
    });
    const offDraft = teamStore.onDraftEvent((ev) => {
      const viewingDraft = store.workspaceView === 'team' && teamStore.activeDraftId === ev.draftId;
      if (ev.kind === 'draft_created') {
        store.showToast(`Created ${ev.persona.name}`, {
          variant: 'success',
          ...(viewingDraft
            ? {}
            : {
                actionLabel: 'Open',
                onAction: () => store.openTeam(ev.persona.id)
              })
        });
      } else if (ev.kind === 'draft_ready' && !viewingDraft) {
        store.showToast(`Bot draft ready: ${ev.name}`, {
          variant: 'info',
          actionLabel: 'View',
          onAction: () => store.openTeamDraft(ev.draftId)
        });
      } else if (ev.kind === 'draft_error' && !viewingDraft) {
        store.showToast(ev.message, {
          variant: 'error',
          actionLabel: 'View',
          onAction: () => store.openTeamDraft(ev.draftId)
        });
      }
    });
    const offMenu = window.clankers?.onMenuCommand?.((command) => runCommand(command, 'menu'));
    const onShellCommand = (e: Event) => {
      const command = (e as CustomEvent<{ command?: ShellCommand }>).detail?.command;
      if (command) runCommand(command, 'palette');
    };
    window.addEventListener('clankers:command', onShellCommand);
    return () => {
      offAlert();
      offDraft();
      offMenu?.();
      window.removeEventListener('clankers:command', onShellCommand);
    };
  });

  // --- Narrow windows ---------------------------------------------------------

  $effect(() => {
    const el = shellEl;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width;
      if (width) shellWidth = width;
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  let wasNarrow = untrack(() => shellWidth < SIDEBAR_AUTO_COLLAPSE_BELOW);
  $effect(() => {
    const narrow = shellWidth < SIDEBAR_AUTO_COLLAPSE_BELOW;
    untrack(() => {
      if (narrow && !sidebarCollapsed) {
        // A transient overlay being dismissed by resize isn't an auto-collapse of a docked sidebar.
        if (!wasNarrow) sidebarAutoCollapsed = true;
        sidebarCollapsed = true;
      } else if (!narrow && sidebarAutoCollapsed) {
        sidebarAutoCollapsed = false;
        sidebarCollapsed = false;
      } else if (!narrow && wasNarrow) {
        sidebarCollapsed = readSidebarCollapsed();
      }
      wasNarrow = narrow;
    });
  });

  // Cmd+B opens the overlay without touching the sidebar, so pull focus in; otherwise Escape would
  // reach the composer (e.g. arming stop) instead of dismissing the overlay.
  $effect(() => {
    if (!sidebarOverlay) return;
    void tick().then(() => {
      const full = document.querySelector<HTMLElement>('.sidebar.full');
      if (!full || full.contains(document.activeElement)) return;
      full.querySelector<HTMLButtonElement>('[data-sidebar-toggle]')?.focus();
    });
  });

  // Re-clamp the in-memory sidebar width (not the persisted one) so chat keeps MIN_MAIN_WIDTH.
  $effect(() => {
    const width = shellWidth;
    untrack(() => {
      if (sidebarCollapsed || sidebarOverlay) return;
      const drawerReserve = store.contextDrawerOpen && !drawerOverlay ? DRAWER_MIN_WIDTH : 0;
      const maxSidebar = Math.max(SIDEBAR_MIN_WIDTH, width - MIN_MAIN_WIDTH - drawerReserve);
      if (store.sidebarWidth > maxSidebar) store.setSidebarWidth(maxSidebar, false);
    });
  });

  function collapseSidebarOverlay() {
    toggleSidebar();
    void tick().then(() =>
      document.querySelector<HTMLButtonElement>('.sidebar.rail [data-sidebar-toggle]')?.focus()
    );
  }

  // The overlay sidebar is a transient navigator: picking a destination dismisses it.
  $effect(() => {
    void store.activeChatId;
    void store.workspaceView;
    void clankWorkspaceId;
    void teamStore.selectedPersona;
    void teamStore.activeDraftId;
    void teamStore.builderVisible;
    untrack(() => {
      if (sidebarOverlay) sidebarCollapsed = true;
    });
  });

  // A floating drawer covers the chat, so keyboard focus follows it in and back out. Keyed on
  // opening only: a window resize that switches an open drawer to overlay must not steal focus.
  let drawerReturnFocus: HTMLElement | null = null;
  $effect(() => {
    if (!drawerOpenInChat || !untrack(() => drawerOverlay)) return;
    const opener = document.activeElement;
    drawerReturnFocus =
      opener instanceof HTMLElement && !opener.closest('.context-drawer') ? opener : null;
    void tick().then(() => {
      const drawer = document.querySelector<HTMLElement>('.chat-workspace > .context-drawer');
      if (!drawer || drawer.contains(document.activeElement)) return;
      drawer.querySelector<HTMLElement>('.drawer-hdr button')?.focus();
    });
    return () => {
      const target = drawerReturnFocus;
      drawerReturnFocus = null;
      void tick().then(() => {
        const active = document.activeElement;
        if (active && active !== document.body && active.isConnected) return;
        (target?.isConnected
          ? target
          : document.querySelector<HTMLElement>('.titlebar-panel-toggle')
        )?.focus();
      });
    };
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

  // While the Team feed is on screen every persona message (and active draft) counts as seen.
  $effect(() => {
    if (store.workspaceView !== 'team') return;
    void teamStore.messages;
    void teamStore.activeDraftId;
    void teamStore.draftSessions;
    teamStore.markSeen();
    teamStore.markActiveDraftSeen();
  });

  /** Same behaviour as the sidebar rail's Team toggle. */
  function toggleTeamWorkspace() {
    if (teamView) store.showChatWorkspace();
    else store.showTeamWorkspace();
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

  function anyModalOpen(): boolean {
    return (
      store.settingsOpen ||
      store.searchOpen ||
      store.projectModalOpen ||
      store.handoffModalOpen ||
      store.setupOpen ||
      store.lightboxAttachment !== null ||
      document.querySelector('[aria-modal="true"]') !== null
    );
  }

  function toggleTheme() {
    const current = document.documentElement.dataset.theme === 'light' ? 'light' : 'dark';
    void store.patchSettings({ theme: current === 'light' ? 'Dark' : 'Light' });
  }

  function viewClanks() {
    const target =
      pillSwarm ??
      swarmStore.allSwarms.find((s) => s.status === 'live') ??
      swarmStore.allSwarms[0];
    if (target) void openClankWorkspace(target.id);
    else store.showToast('No clanks yet — launch one from a chat');
  }

  function runCommand(command: ShellCommand, source: 'menu' | 'keyboard' | 'palette') {
    if (command === 'stop-generation') {
      if (store.isActiveChatStreaming) void store.stopGeneration();
      return;
    }
    // Search toggles itself closed; everything else waits until modals are dismissed so
    // shortcuts never stack a second modal or act behind one. Palette commands close search first.
    if (command === 'search') {
      if (store.searchOpen) store.searchOpen = false;
      else if (!anyModalOpen()) store.searchOpen = true;
      return;
    }
    if (source !== 'palette' && anyModalOpen()) return;

    switch (command) {
      case 'new-chat':
        clankWorkspaceId = null;
        store.newChat();
        break;
      case 'setup':
        store.openSetup();
        break;
      case 'settings':
        // Open-only: closing goes through Modal so its unsaved-changes guard applies.
        store.settingsOpen = true;
        break;
      case 'toggle-sidebar':
        toggleSidebar();
        break;
      case 'toggle-panel':
        toggleRightPanel();
        break;
      case 'toggle-theme':
        toggleTheme();
        break;
      case 'view-team':
        clankWorkspaceId = null;
        store.showTeamWorkspace();
        break;
      case 'view-clanks':
        viewClanks();
        break;
      case 'cycle-transcript-detail':
        cycleTranscriptDetail();
        break;
      case 'side-chat':
        void startSideChat();
        break;
    }
  }

  const isPrimaryMod = (e: KeyboardEvent) => (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey;

  /** `viaMenu`: Electron's menu accelerators already deliver these through onMenuCommand. */
  const KEY_COMMANDS: { match: (e: KeyboardEvent) => boolean; command: ShellCommand; viaMenu: boolean }[] = [
    { match: (e) => isPrimaryMod(e) && e.key.toLowerCase() === 'n', command: 'new-chat', viaMenu: true },
    { match: (e) => isPrimaryMod(e) && e.key.toLowerCase() === 'k', command: 'search', viaMenu: true },
    { match: (e) => isPrimaryMod(e) && e.key.toLowerCase() === 'b', command: 'toggle-sidebar', viaMenu: true },
    { match: (e) => isPrimaryMod(e) && e.key === ',', command: 'settings', viaMenu: true },
    { match: (e) => isPrimaryMod(e) && e.key === '\\', command: 'toggle-panel', viaMenu: true },
    { match: (e) => isPrimaryMod(e) && e.key === '.', command: 'stop-generation', viaMenu: true },
    // Ctrl (not Cmd) on every platform, so it never collides with Cmd+O on macOS.
    {
      match: (e) =>
        e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'o',
      command: 'cycle-transcript-detail',
      viaMenu: false
    },
    { match: (e) => isPrimaryMod(e) && e.key === ';', command: 'side-chat', viaMenu: false }
  ];

  function selectModelByShortcut(target: string) {
    if (store.isActiveChatStreaming) {
      store.showToast('Wait for the response to finish before switching models');
      return;
    }
    const families = buildUnifiedModelFamilies(store.providerModels, store.agents, store.integrations);
    const fam = resolveModelFamilyForShortcut(target, families);
    if (!fam) {
      const label = describeShortcutAction({ type: 'select-model', model: target }, families);
      store.showToast(`${label} isn’t available right now`);
      return;
    }
    const resolved = resolveModelForEffort(fam, store.effort);
    void store.setModel(resolved, fam.agentId);
    store.showToast(`Switched to ${fam.label}`);
  }

  function handleGlobalKeydown(e: KeyboardEvent) {
    if (!e.defaultPrevented && !anyModalOpen()) {
      const userBinding = shortcutsStore.findMatch(e, {
        isMac,
        inChat: !teamView && !clankView
      });
      if (userBinding) {
        e.preventDefault();
        if (userBinding.action.type === 'select-model') {
          selectModelByShortcut(userBinding.action.model);
        } else {
          runCommand(userBinding.action.command, 'keyboard');
        }
        return;
      }
    }

    const binding = KEY_COMMANDS.find((b) => b.match(e));
    if (binding) {
      if (binding.viaMenu && isElectron) return;
      e.preventDefault();
      runCommand(binding.command, 'keyboard');
      return;
    }
    // Modals, popovers and the lightbox own Escape via escapeStack. The drawer stays on this
    // bubble-phase listener on purpose: as a stack layer it would swallow Escape before the
    // composer could use it (stop generation, close its menus).
    if (e.key === 'Escape' && !e.defaultPrevented && !hasEscapeLayers()) {
      if (sidebarOverlay) collapseSidebarOverlay();
      else if (store.contextDrawerOpen && !teamView && !clankView) store.contextDrawerOpen = false;
    }
  }
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<div class="app-frame">
  <AppTitlebar>
    {#snippet breadcrumb()}
      <TitlebarBreadcrumb
        view={clankView ? 'clank' : teamView ? 'team' : 'chat'}
        clankMeta={clankWorkspaceMeta}
      />
    {/snippet}
    {#snippet actions()}
      <TitlebarActions
        {drawerOpenInChat}
        onToggleRightPanel={toggleRightPanel}
      />
    {/snippet}
  </AppTitlebar>

  <ConnectionBanners />

  <div
    class="shell"
    class:drawer-overlay={drawerOverlay}
    class:sidebar-collapsed={sidebarCollapsed}
    class:sidebar-overlay={sidebarOverlay}
    class:sidebar-animating={sidebarAnimating}
    style:--sidebar-w={`${store.sidebarWidth}px`}
    bind:this={shellEl}
  >
    <div class="sidebar-slot">
      <Sidebar collapsed={sidebarCollapsed} onToggleCollapsed={toggleSidebar} />
    </div>

    {#if sidebarOverlay}
      <!-- Pointer-only dismiss; keyboard users close the overlay with Escape or the sidebar toggle. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="overlay-scrim sidebar-scrim" aria-hidden="true" onclick={collapseSidebarOverlay}></div>
    {/if}

    {#if !sidebarCollapsed && !sidebarOverlay}
    <ResizeHandle
      label="Resize sidebar"
      side="left"
      value={store.sidebarWidth}
      min={SIDEBAR_MIN_WIDTH}
      defaultValue={SIDEBAR_DEFAULT_WIDTH}
      getEffectiveMax={() => {
        const containerW = shellEl?.clientWidth ?? window.innerWidth;
        const drawerReserve =
          store.contextDrawerOpen && !drawerOverlay
            ? Math.min(store.contextDrawerWidth, DRAWER_MIN_WIDTH)
            : 0;
        return Math.max(SIDEBAR_MIN_WIDTH, containerW - MIN_MAIN_WIDTH - drawerReserve);
      }}
      insetTop={6}
      insetBottom={12}
      onChange={(w) => store.setSidebarWidth(w, false)}
      onCommit={(w) => store.setSidebarWidth(w, true)}
    />
    {/if}

    <main class="workspace-main" bind:this={mainEl}>
      {#if teamView}
        <TeamPanel variant="full" />
      {:else if clankView}
        <section class="expanded-workspace" aria-label="Clank workspace">
          <WorkspaceHeaderBar
            title={clankWorkspaceMeta?.title || 'Clank'}
            titleHint={clankWorkspaceMeta?.repo_root}
            collapseLabel="Collapse to drawer"
            onBack={closeClankWorkspace}
            onCollapse={() => void collapseClankToDrawer()}
          />
          <div class="expanded-workspace-body">
            <SwarmPanel />
          </div>
        </section>
      {:else if terminalView}
        <section class="expanded-workspace" aria-label="Full screen terminal">
          <WorkspaceHeaderBar
            title="Terminal"
            collapseLabel="Side panel"
            onBack={() => (terminalStore.fullscreen = false)}
            onCollapse={() => openDrawerTab('terminal')}
          />
          <div class="expanded-workspace-body">
            <TerminalPanel fullscreen={true} />
          </div>
        </section>
      {:else}
        <!-- One layout for both modes so toggling split never remounts the primary ChatView. -->
        <div
          class="split-layout"
          class:single={!splitOpen}
          class:stacked={splitOpen && splitStacked}
          style:--split-primary-extra={`${splitLayout.primaryExtra}px`}
        >
          <div class="split-pane">
            <ChatView />
          </div>
          {#if splitOpen && store.splitChatId}
            <div
              class="split-divider"
              role="separator"
              aria-orientation={splitStacked ? 'horizontal' : 'vertical'}
            ></div>
            <div class="split-pane">
              <ChatView
                chatId={store.splitChatId}
                isSplitPane={true}
                onCloseSplit={() => store.closeSplitView()}
              />
            </div>
          {/if}
        </div>
      {/if}

      {#if drawerOverlay && drawerOpenInChat}
        <!-- Pointer-only dismiss; Escape and the drawer's close button cover keyboard users. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div
          class="overlay-scrim drawer-scrim"
          aria-hidden="true"
          onclick={() => (store.contextDrawerOpen = false)}
        ></div>
      {/if}

      <ToastStack />
    </main>
  </div>
</div>

{#if settingsModal.mounted}
  {#await import('./lib/components/SettingsModal.svelte') then { default: SettingsModal }}
    <SettingsModal />
  {/await}
{/if}

{#if setupModal.mounted}
  {#await import('./lib/components/SetupModal.svelte') then { default: SetupModal }}
    <SetupModal />
  {/await}
{/if}

{#if projectModal.mounted}
  {#await import('./lib/components/ProjectModal.svelte') then { default: ProjectModal }}
    <ProjectModal />
  {/await}
{/if}

{#if store.searchOpen}
  {#await import('./lib/components/SearchModal.svelte') then { default: SearchModal }}
    <SearchModal />
  {/await}
{/if}

{#if handoffModal.mounted}
  {#await import('./lib/components/HandoffModal.svelte') then { default: HandoffModal }}
    <HandoffModal />
  {/await}
{/if}

{#if store.lightboxAttachment}
  {#await import('./lib/components/ImageLightbox.svelte') then { default: ImageLightbox }}
    <ImageLightbox />
  {/await}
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

  /* The handle's track is `auto` in both states (its negative margins make it 0 wide) so the
     track lists stay interpolable; `0px` vs `auto` would make the transition jump discretely. */
  .shell {
    position: relative;
    flex: 1;
    min-height: 0;
    width: 100%;
    display: grid;
    grid-template-columns: var(--sidebar-w, 248px) auto minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    overflow: hidden;
    background: var(--bg-sidebar);
  }

  .shell.sidebar-collapsed,
  .shell.sidebar-overlay {
    grid-template-columns: 52px auto minmax(0, 1fr);
  }

  /* The rail keeps its track; the full sidebar floats over the chat from the slot. */
  /* Above an overlay drawer (--z-overlay) when both float at once; still below modals. */
  .shell.sidebar-overlay .sidebar-slot {
    overflow: visible;
    z-index: calc(var(--z-overlay) + 2);
  }

  .shell.sidebar-overlay .sidebar-slot :global(.sidebar.full) {
    max-width: calc(100vw - 48px);
    box-shadow: var(--shadow-pop);
  }

  .overlay-scrim {
    position: absolute;
    inset: 0;
    z-index: calc(var(--z-overlay) - 1);
    background: rgba(0, 0, 0, 0.18);
  }

  .overlay-scrim.sidebar-scrim {
    z-index: calc(var(--z-overlay) + 1);
  }

  .shell.sidebar-animating {
    transition: grid-template-columns var(--dur-slow, 280ms) var(--ease-in-out);
  }

  /* ResizeHandle also sets this root class while dragging; keep drags 1:1. */
  :global(:root.is-resizing-col) .shell {
    transition: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .shell.sidebar-animating {
      transition: none;
    }
  }

  .sidebar-slot {
    grid-column: 1;
    grid-row: 1;
    position: relative;
    min-width: 0;
    overflow: hidden;
  }

  .shell > :global(.resize-handle) {
    grid-column: 2;
    grid-row: 1;
  }

  .workspace-main {
    grid-column: 3;
    grid-row: 1;
    position: relative;
    min-width: 0;
    height: calc(100% - 6px);
    margin: 0 6px 6px 0;
    border-radius: 8px;
    background: var(--bg-chat);
    display: flex;
    overflow: hidden;
  }

  /* Narrow windows: the drawer floats over the chat instead of crushing it. */
  .shell.drawer-overlay :global(.chat-workspace > .context-drawer) {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    z-index: var(--z-overlay);
    max-width: calc(100% - 48px);
    box-shadow: var(--shadow-pop);
  }

  .shell.drawer-overlay :global(.chat-workspace > .resize-handle) {
    display: none;
  }

  .split-layout {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: grid;
    /* The primary pane also hosts the docked drawer, so it takes that extra width and both chat
       columns stay equal instead of the drawer eating the primary chat. */
    grid-template-columns:
      minmax(
        0,
        calc((100% - 1px - var(--split-primary-extra, 0px)) / 2 + var(--split-primary-extra, 0px))
      )
      1px minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }

  .split-layout.single {
    grid-template-columns: minmax(0, 1fr);
  }

  .split-layout.stacked {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) 1px minmax(0, 1fr);
  }

  /* Not positioned, so the narrow-window overlay drawer still anchors to .workspace-main. */
  .split-pane {
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .split-divider {
    background: var(--border-subtle);
  }

  .expanded-workspace {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .expanded-workspace-body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
</style>
