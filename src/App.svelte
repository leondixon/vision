<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import {
    ArrowLeft,
    Brain,
    CircleAlert,
    CircleCheck,
    FileText,
    GitBranch,
    Info,
    Maximize2,
    MessagesSquare,
    Minimize2,
    Network,
    RefreshCw,
    ScrollText,
    Terminal,
    WifiOff,
    X
  } from 'lucide-svelte';
  import Sidebar from './lib/components/Sidebar.svelte';
  import ChatView from './lib/components/ChatView.svelte';
  import TeamPanel from './lib/components/TeamPanel.svelte';
  import ResizeHandle from './lib/components/ResizeHandle.svelte';
  import RobotAvatar from './lib/components/RobotAvatar.svelte';
  import SwarmPanel from './lib/components/swarm/SwarmPanel.svelte';
  import TerminalPanel from './lib/components/TerminalPanel.svelte';
  import { hasEscapeLayers } from './lib/escapeStack';
  import type { MenuCommand } from './lib/types';
  import {
    DRAWER_MIN_WIDTH,
    MIN_MAIN_WIDTH,
    computeSplitLayout,
    SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MAX_WIDTH,
    SIDEBAR_MIN_WIDTH
  } from './lib/panelResize';
  import { store, type Toast } from './lib/stores/app.svelte';
  import { swarmStore, type SwarmAlert } from './lib/stores/swarm.svelte';
  import { teamStore } from './lib/stores/team.svelte';
  import { terminalStore } from './lib/stores/terminal.svelte';

  const SIDEBAR_COLLAPSED_KEY = 'clankers.sidebarCollapsed';
  /** Below this shell width the right drawer floats over the chat instead of squeezing it. */
  const DRAWER_OVERLAY_BELOW = 1000;
  /** Below this shell width the sidebar auto-collapses to its rail. */
  const SIDEBAR_AUTO_COLLAPSE_BELOW = 860;
  /** Grace period before showing the reconnect strip, so brief WS blips don't flash it. */
  const WS_STRIP_DELAY_MS = 1500;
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

  const TRANSCRIPT_MODE_LABELS = { normal: 'Normal', thinking: 'Thinking', verbose: 'Verbose' } as const;

  const platform =
    typeof window !== 'undefined'
      ? (window.clankers?.platform ??
        (/mac/i.test(navigator.platform) ? 'darwin' : 'other'))
      : 'other';
  const isMac = platform === 'darwin';
  const isWin = platform === 'win32';
  const isElectron = typeof window !== 'undefined' && Boolean(window.clankers?.isElectron);

  function shortcut(key: string): string {
    return isMac ? `⌘${key}` : `Ctrl+${key}`;
  }

  let shellEl = $state<HTMLElement | null>(null);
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
  const terminalRunningCount = $derived(terminalStore.runningCountForChat(store.activeChatId));
  const terminalTotalCount = $derived(terminalStore.sessionsForChat(store.activeChatId).length);
  const clankWorkspaceMeta = $derived(
    clankWorkspaceId ? (swarmStore.allSwarms.find((s) => s.id === clankWorkspaceId) ?? null) : null
  );

  const breadcrumbChat = $derived(teamView || clankView ? null : store.activeChat);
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

  const isMacElectron = isElectron && isMac;
  const isWinElectron = isElectron && isWin;
  const diffFileCount = $derived(store.activeGitDiff?.files?.length ?? 0);
  const sideChatCount = $derived(store.activeChatSideChats.length);
  const chatWorkspaceActive = $derived(!teamView && !clankView && !terminalView);
  const showSideChatPill = $derived(
    sideChatCount > 0 || (chatWorkspaceActive && Boolean(store.activeChatId))
  );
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
  const pillSwarmLive = $derived(pillSwarm?.status === 'live');
  /** Prefer live snapshot states so stopped/killed members don't inflate the active count. */
  const pillSwarmActive = $derived.by(() => {
    if (!pillSwarm) return 0;
    const snap = swarmStore.snapshot;
    if (snap && snap.meta.id === pillSwarm.id) {
      return snap.members.filter(
        (m) => m.name !== 'coordinator' && (m.state === 'working' || m.state === 'waiting')
      ).length;
    }
    return pillSwarm.active_members;
  });
  const pillAttention = $derived(swarmStore.attentionCountForChat(store.activeChatId));
  const otherClankAttention = $derived(Math.max(0, swarmStore.totalAttentionCount - pillAttention));
  const docFileCount = $derived(store.chatMarkdownFiles.length);
  const docOpenCommentCount = $derived(store.totalOpenDocCommentCount);
  const docsTabOpen = $derived(
    !teamView && !clankView && store.contextDrawerOpen && store.contextDrawerTab === 'docs'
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

  /** Like Team view: from the expanded clank the drawer isn't visible, so this always opens it. */
  function toggleRightPanel() {
    if (clankView) {
      clankWorkspaceId = null;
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
    const offMenu = window.clankers?.onMenuCommand?.((command) => runCommand(command, 'menu'));
    const onShellCommand = (e: Event) => {
      const command = (e as CustomEvent<{ command?: ShellCommand }>).detail?.command;
      if (command) runCommand(command, 'palette');
    };
    window.addEventListener('clankers:command', onShellCommand);
    return () => {
      offAlert();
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

  // --- Backend connection strip -------------------------------------------------

  let wsStripVisible = $state(false);
  $effect(() => {
    if (!store.ready || store.wsConnected || store.initError) {
      wsStripVisible = false;
      return;
    }
    const timer = setTimeout(() => (wsStripVisible = true), WS_STRIP_DELAY_MS);
    return () => clearTimeout(timer);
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

  /** Same behaviour as the sidebar rail's Team toggle. */
  function toggleTeamWorkspace() {
    if (teamView) store.showChatWorkspace();
    else store.openTeam('all');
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
        store.openTeam('all');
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

  function handleGlobalKeydown(e: KeyboardEvent) {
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
  <header
    class="app-titlebar"
    class:mac-inset={isMacElectron}
    class:is-win={isWinElectron}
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

    {#if clankView}
      <nav class="titlebar-breadcrumb" aria-label="Current view">
        <span class="crumb-project">Clank</span>
        <span class="crumb-sep" aria-hidden="true">›</span>
        <span class="crumb-chat" aria-current="page" title={clankWorkspaceMeta?.repo_root}>
          {clankWorkspaceMeta?.title || 'Clank'}
        </span>
      </nav>
    {:else if teamView}
      <nav class="titlebar-breadcrumb" aria-label="Current view">
        {#if teamStore.builderVisible}
          <span class="crumb-project">Team</span>
          <span class="crumb-sep" aria-hidden="true">›</span>
          <span class="crumb-chat" aria-current="page">New Persona</span>
        {:else if teamCrumbPersona}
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
      {#if chatWorkspaceActive && store.transcriptDetailMode !== 'normal'}
        <button
          type="button"
          class="titlebar-diff-pill titlebar-detail-pill"
          aria-label={`Transcript detail: ${TRANSCRIPT_MODE_LABELS[store.transcriptDetailMode]}. Change detail level`}
          aria-keyshortcuts="Control+O"
          title="Transcript detail level (Ctrl+O to cycle)"
          onclick={cycleTranscriptDetail}
        >
          {#if store.transcriptDetailMode === 'thinking'}
            <Brain size={13} aria-hidden="true" />
          {:else}
            <ScrollText size={13} aria-hidden="true" />
          {/if}
          <span class="pill-word">{TRANSCRIPT_MODE_LABELS[store.transcriptDetailMode]}</span>
        </button>
      {/if}

      {#if showSideChatPill}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={sideChatTabOpen}
          aria-pressed={sideChatCount > 0 ? sideChatTabOpen : undefined}
          aria-label={sideChatCount > 0
            ? `Side chats (${sideChatCount})`
            : 'Start a side chat'}
          aria-keyshortcuts={isMac ? 'Meta+;' : 'Control+;'}
          title={sideChatCount > 0
            ? `${sideChatTabOpen ? 'Hide' : 'View'} ${sideChatCount} side ${sideChatCount === 1 ? 'chat' : 'chats'}`
            : `Start a side chat (${shortcut(';')})`}
          onclick={handleSideChatPill}
        >
          <MessagesSquare size={13} aria-hidden="true" />
          {#if sideChatCount > 0}
            <span
              >{sideChatCount}<span class="pill-word"
                >&nbsp;side {sideChatCount === 1 ? 'chat' : 'chats'}</span
              ></span
            >
          {:else}
            <span class="pill-word">Side chat</span>
          {/if}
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
        title={teamView ? 'Back to chat' : 'Open Team'}
        onclick={toggleTeamWorkspace}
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
          {#if docFileCount > 0}
            <span><span class="pill-word">Docs&nbsp;·&nbsp;</span>{docFileCount}</span>
          {:else}
            <span class="pill-word">Docs</span>
          {/if}
          {#if docOpenCommentCount > 0}
            <span class="docs-pill-count" aria-hidden="true">{docOpenCommentCount}</span>
          {/if}
        </button>
      {/if}

      {#if terminalTotalCount > 0}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={(drawerOpenInChat && store.contextDrawerTab === 'terminal') || terminalView}
          aria-pressed={(drawerOpenInChat && store.contextDrawerTab === 'terminal') || terminalView}
          aria-label={`Open Terminal (${terminalRunningCount} running)`}
          title="Open Terminal"
          onclick={() => openDrawerTab('terminal')}
        >
          <Terminal size={13} aria-hidden="true" />
          <span
            ><span class="pill-word">Terminal</span>{#if terminalRunningCount > 0}&nbsp;·&nbsp;{terminalRunningCount}{/if}</span
          >
        </button>
      {/if}

      {#if diffFileCount > 0}
        <button
          type="button"
          class="titlebar-diff-pill"
          class:active={drawerOpenInChat && store.contextDrawerTab === 'diff'}
          aria-pressed={drawerOpenInChat && store.contextDrawerTab === 'diff'}
          aria-label={`Open Git Diff (${diffFileCount} changed ${diffFileCount === 1 ? 'file' : 'files'})`}
          title={`View ${diffFileCount} changed ${diffFileCount === 1 ? 'file' : 'files'}`}
          onclick={() => openDrawerTab('diff')}
        >
          <GitBranch size={13} aria-hidden="true" />
          <span
            >{diffFileCount}<span class="pill-word"
              >&nbsp;{diffFileCount === 1 ? 'file' : 'files'}</span
            ></span
          >
        </button>
      {/if}

      {#if pillSwarm}
        <span class="titlebar-swarm-group">
          <button
            type="button"
            class="titlebar-swarm-pill"
            class:live={pillSwarmLive}
            class:active={drawerOpenInChat && store.contextDrawerTab === 'swarm'}
            aria-pressed={drawerOpenInChat && store.contextDrawerTab === 'swarm'}
            aria-label={`Open Clank: ${pillSwarm.title || pillSwarm.id} (${pillSwarmLive ? 'live' : String(pillSwarm.status)}${pillSwarmActive > 0 ? `, ${pillSwarmActive} active` : ''}${pillAttention > 0 ? `, ${pillAttention} need attention` : ''})`}
            title={pillSwarm.title || 'Clank'}
            onclick={openSwarmPanel}
          >
            <Network size={13} aria-hidden="true" />
            {#if pillSwarmLive}
              <span class="swarm-pill-dot" aria-hidden="true"></span>
            {/if}
            {#if pillSwarmLive && pillSwarmActive > 0}
              <span><span class="pill-word">Clank&nbsp;·&nbsp;</span>{pillSwarmActive}</span>
            {:else}
              <span class="pill-word">Clank</span>
            {/if}
            {#if pillAttention > 0}
              <span class="attention-badge" aria-hidden="true">▲ {pillAttention}</span>
            {/if}
          </button>
          <button
            type="button"
            class="titlebar-swarm-expand"
            class:active={clankView}
            aria-pressed={clankView}
            aria-label={clankView ? 'Collapse clank to drawer' : 'Expand clank to full workspace'}
            title={clankView ? 'Collapse to drawer' : 'Expand clank'}
            onclick={toggleClankExpanded}
          >
            {#if clankView}
              <Minimize2 size={12} aria-hidden="true" />
            {:else}
              <Maximize2 size={12} aria-hidden="true" />
            {/if}
          </button>
        </span>
      {/if}

      {#if otherClankAttention > 0}
        <button
          type="button"
          class="titlebar-attention-pill"
          aria-label={`${otherClankAttention} clank ${otherClankAttention === 1 ? 'member needs' : 'members need'} attention in other chats`}
          title="Clank members need attention"
          onclick={viewFirstAttention}
        >
          <span aria-hidden="true">▲ {otherClankAttention}</span>
          <span class="sr-only">View</span>
        </button>
      {/if}

      <button
        type="button"
        class="titlebar-panel-toggle"
        class:active={drawerOpenInChat}
        aria-pressed={drawerOpenInChat}
        aria-label={diffFileCount > 0
          ? `Toggle right panel (${diffFileCount} changed files)`
          : 'Toggle right panel'}
        title={`Toggle right panel (${shortcut('\\')})`}
        onclick={toggleRightPanel}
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

  {#if wsStripVisible}
    <div class="ws-strip" role="status">
      <WifiOff size={13} aria-hidden="true" />
      <span class="ws-strip-text">Reconnecting to backend…</span>
      <button
        type="button"
        class="btn btn-secondary ws-retry-btn"
        onclick={() => store.reconnectWs()}
      >
        <RefreshCw size={12} aria-hidden="true" />
        Retry
      </button>
    </div>
  {/if}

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
      max={SIDEBAR_MAX_WIDTH}
      defaultValue={SIDEBAR_DEFAULT_WIDTH}
      getEffectiveMax={() => {
        const containerW = shellEl?.clientWidth ?? window.innerWidth;
        const drawerReserve =
          store.contextDrawerOpen && !drawerOverlay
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

    <main class="workspace-main">
      {#if teamView}
        <TeamPanel variant="full" />
      {:else if clankView}
        <section class="clank-workspace" aria-label="Clank workspace">
          <div class="clank-workspace-bar">
            <button type="button" class="btn btn-ghost clank-bar-btn" onclick={closeClankWorkspace}>
              <ArrowLeft size={14} aria-hidden="true" />
              Back to chat
            </button>
            <span class="clank-workspace-title" title={clankWorkspaceMeta?.repo_root}>
              {clankWorkspaceMeta?.title || 'Clank'}
            </span>
            <button
              type="button"
              class="btn btn-secondary clank-bar-btn"
              onclick={() => void collapseClankToDrawer()}
            >
              <Minimize2 size={13} aria-hidden="true" />
              Collapse to drawer
            </button>
          </div>
          <div class="swarm-workspace-expanded">
            <SwarmPanel />
          </div>
        </section>
      {:else if terminalView}
        <section class="clank-workspace" aria-label="Full screen terminal">
          <div class="clank-workspace-bar">
            <button
              type="button"
              class="btn btn-ghost clank-bar-btn"
              onclick={() => (terminalStore.fullscreen = false)}
            >
              <ArrowLeft size={14} aria-hidden="true" />
              Back to chat
            </button>
            <span class="clank-workspace-title">Terminal</span>
            <button
              type="button"
              class="btn btn-secondary clank-bar-btn"
              onclick={() => openDrawerTab('terminal')}
            >
              <Minimize2 size={13} aria-hidden="true" />
              Side panel
            </button>
          </div>
          <div class="swarm-workspace-expanded">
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
    </main>
  </div>
</div>

{#if settingsModal.mounted}
  {#await import('./lib/components/SettingsModal.svelte') then { default: SettingsModal }}
    <SettingsModal />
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

  /* Keep .titlebar-actions clear of the Windows titleBarOverlay caption buttons. */
  .app-titlebar.is-win {
    padding-right: calc(100vw - env(titlebar-area-width, 100vw) + 12px);
  }

  .app-titlebar-brand-wrap {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .app-titlebar-icon {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    object-fit: cover;
    image-rendering: pixelated;
    box-shadow: 0 0 0 1px var(--border-subtle);
  }

  .app-titlebar-brand {
    font-size: 13.5px;
    font-weight: 700;
    color: var(--text-strong);
    letter-spacing: -0.02em;
  }

  .titlebar-breadcrumb {
    flex: 1 1 auto;
    min-width: 0;
    margin: 0 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-secondary);
  }

  /* no-drag so hovering a segment shows its title tooltip; the gaps still drag the window. */
  .crumb-project,
  .crumb-chat {
    -webkit-app-region: no-drag;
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
    flex: 0 1 auto;
    max-width: 520px;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
    color: var(--text-primary);
  }

  .titlebar-actions {
    -webkit-app-region: no-drag;
    flex: none;
    margin-left: auto;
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
    transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease, border-color var(--motion-fast) ease;
  }

  .titlebar-team-pill:hover,
  .titlebar-team-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .titlebar-team-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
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
    transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease, border-color var(--motion-fast) ease;
  }

  .titlebar-diff-pill:hover,
  .titlebar-diff-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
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
    transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease, border-color var(--motion-fast) ease;
  }

  .titlebar-swarm-pill.live {
    border-color: var(--success-border);
    color: var(--text-primary);
  }

  .titlebar-swarm-pill:hover,
  .titlebar-swarm-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .titlebar-swarm-pill:focus-visible,
  .titlebar-diff-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .titlebar-swarm-group {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }

  .titlebar-swarm-expand {
    width: 24px;
    height: 24px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
  }

  .titlebar-swarm-expand:hover,
  .titlebar-swarm-expand.active {
    background: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .attention-badge {
    font-size: var(--text-2xs);
    font-weight: 700;
    color: var(--warning);
    font-variant-numeric: tabular-nums;
  }

  .titlebar-attention-pill {
    height: 24px;
    padding: 0 8px;
    border-radius: 999px;
    border: 1px solid var(--warning-border);
    background: var(--warning-soft);
    color: var(--warning);
    font-size: 11px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    cursor: pointer;
    font-variant-numeric: tabular-nums;
  }

  .titlebar-attention-pill:hover {
    border-color: var(--warning);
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

  /* Narrow windows: pills drop their words (each keeps its aria-label and title) so the panel
     toggle never gets pushed off the right edge. */
  @media (max-width: 680px) {
    .app-titlebar-brand,
    .pill-word {
      display: none;
    }

    .titlebar-breadcrumb {
      margin: 0 8px;
    }

    .titlebar-actions {
      gap: 4px;
    }

    .titlebar-team-pill,
    .titlebar-diff-pill,
    .titlebar-swarm-pill {
      padding: 0 7px;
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
    transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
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
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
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
    border: 1px solid var(--border-subtle);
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

  .clank-workspace {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .clank-workspace-bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 44px;
    padding: 0 10px;
    border-bottom: 1px solid var(--border-subtle);
  }

  .clank-workspace-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    color: var(--text-strong);
  }

  .clank-bar-btn {
    height: 28px;
    padding: 0 10px;
  }

  .swarm-workspace-expanded {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .ws-strip {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
    margin: 0 6px 6px;
    padding: 3px 6px 3px 12px;
    border-radius: var(--radius-md);
    background: var(--warning-soft);
    border: 1px solid var(--warning-border);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .ws-strip > :global(svg) {
    flex: none;
    color: var(--warning);
  }

  .ws-strip-text {
    flex: 1;
    min-width: 0;
  }

  .ws-retry-btn {
    flex: none;
    height: 22px;
    padding: 0 8px;
    font-size: var(--text-sm);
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
    border-radius: var(--radius-md);
    color: var(--text-strong);
    font-size: 13px;
    font-weight: 500;
    box-shadow: var(--shadow-toast);
    animation: toast-in var(--motion-base) var(--ease-out);
  }

  .toast-success {
    border-color: var(--success-border);
  }

  .toast-error {
    border-color: var(--danger-border);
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
