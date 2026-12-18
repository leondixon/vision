<script lang="ts">
  import { tick } from 'svelte';
  import { AlertTriangle, ArrowUpCircle, Bot, ChevronDown, Download, Inbox, Loader2, MessageSquare, PanelLeftClose, Plus, RefreshCw, Search, Settings } from 'lucide-svelte';
  import BrandLogo from './BrandLogo.svelte';
  import SidebarChatContextMenu, {
    type ChatContextAction
  } from './sidebar/SidebarChatContextMenu.svelte';
  import SidebarChatRow from './sidebar/SidebarChatRow.svelte';
  import SidebarInboxTab from './sidebar/SidebarInboxTab.svelte';
  import SidebarRail from './sidebar/SidebarRail.svelte';
  import SidebarRunningSection from './sidebar/SidebarRunningSection.svelte';
  import SidebarClaudeDesktopSection from './sidebar/SidebarClaudeDesktopSection.svelte';
  import SidebarTeamTab from './sidebar/SidebarTeamTab.svelte';
  import { Badge, Button, EmptyState, IconButton, SegmentedControl, Tabs, tabId, tabPanelId } from './ui';
  import type { SegmentedOption, TabItem } from './ui';
  import { deriveAgentUpdateDisplay } from '../agentUpdates';
  import { resolveInboxBot } from '../botInbox';
  import { teamStore } from '../stores/team.svelte';
  import type { SidebarTab } from '../uiState';
  import {
    collectChatIdsNeedingInput,
    deriveChatSessionStatus,
    deriveChatStatusBucket,
    groupChatsByStatus,
    isChatHeldInUnread,
    pruneHeldUnreadChatIds,
    type ChatSessionStatus,
    type ChatStatusBucket
  } from '../chatStatus';
  import { ms } from '../motion';
  import { store } from '../stores/app.svelte';
  import { swarmStore } from '../stores/swarm.svelte';
  import { deriveAppUpdateDisplay } from '../appUpdate';
  import type { Chat } from '../types';

  interface Props {
    collapsed?: boolean;
    onToggleCollapsed?: () => void;
  }

  let { collapsed = false, onToggleCollapsed }: Props = $props();

  const IS_MAC =
    typeof window !== 'undefined' &&
    /^(darwin|mac)/i.test(window.clankers?.platform ?? navigator.platform ?? '');
  const MOD = IS_MAC ? '⌘' : 'Ctrl+';

  const GROUP_BY_KEY = 'clankers.sidebarGroupBy';
  const PINNED_COLLAPSED_KEY = 'clankers.sidebarPinnedCollapsed';
  const INBOX_COLLAPSED_KEY = 'clankers.sidebarBotInboxCollapsed';
  const TABS_ID_PREFIX = 'sidebar';

  function readStorage(key: string): string | null {
    try {
      return localStorage.getItem(key);
    } catch {
      return null;
    }
  }

  function writeStorage(key: string, value: string) {
    try {
      localStorage.setItem(key, value);
    } catch {
      // Storage can be unavailable (private mode); the toggle still works for this session.
    }
  }

  interface ChatGroup {
    key: string;
    label: string;
    chats: Chat[];
    count?: number;
  }

  type SidebarGroupBy = 'status' | 'date' | 'repo';

  const GROUP_BY_OPTIONS: SegmentedOption<SidebarGroupBy>[] = [
    { value: 'status', label: 'Status' },
    { value: 'date', label: 'Date' },
    { value: 'repo', label: 'Repo' }
  ];

  function readGroupBy(): SidebarGroupBy {
    const stored = readStorage(GROUP_BY_KEY);
    if (stored === 'status' || stored === 'date' || stored === 'repo') return stored;
    return 'status';
  }

  const DAY_MS = 86_400_000;

  let renamingChatId = $state<string | null>(null);
  let renameDraft = $state('');
  let showArchived = $state(false);
  let confirmingDeleteId = $state<string | null>(null);
  let focusedChatId = $state<string | null>(null);
  let scrollEl = $state<HTMLElement | null>(null);
  let now = $state(Date.now());
  let groupBy = $state<SidebarGroupBy>(readGroupBy());
  let pinnedCollapsed = $state(readStorage(PINNED_COLLAPSED_KEY) === '1');
  let inboxCollapsed = $state(readStorage(INBOX_COLLAPSED_KEY) === '1');

  interface ChatContextMenu {
    /** Bumped per open so the menu remounts (re-clamps and refocuses) even for the same chat. */
    seq: number;
    chatId: string;
    x: number;
    y: number;
    confirmingDelete: boolean;
    returnFocus: HTMLElement | null;
  }
  let ctxMenu = $state<ChatContextMenu | null>(null);
  let ctxMenuSeq = 0;

  function togglePinnedCollapsed() {
    pinnedCollapsed = !pinnedCollapsed;
    writeStorage(PINNED_COLLAPSED_KEY, pinnedCollapsed ? '1' : '0');
  }

  function toggleInboxCollapsed() {
    inboxCollapsed = !inboxCollapsed;
    writeStorage(INBOX_COLLAPSED_KEY, inboxCollapsed ? '1' : '0');
  }

  function isCollapsedGroup(key: string): boolean {
    return (key === 'pinned' && pinnedCollapsed) || (key === 'inbox' && inboxCollapsed);
  }

  function setGroupBy(mode: SidebarGroupBy) {
    cancelStatusFlipAnims();
    movingChatId = null;
    if (mode !== 'status' && heldUnreadChatIds.size > 0) {
      heldUnreadChatIds = new Set();
    }
    groupBy = mode;
    writeStorage(GROUP_BY_KEY, mode);
  }

  const teamView = $derived(store.workspaceView === 'team');
  const teamUnread = $derived(!teamView && (teamStore.hasUnread || teamStore.hasUnreadDrafts));
  const teamTabLabel = $derived.by(() => {
    const parts = ['Bots'];
    if (teamStore.pendingCount > 0) parts.push(`${teamStore.pendingCount} pending`);
    if (teamStore.sidebarDrafts.length > 0) {
      parts.push(
        `${teamStore.sidebarDrafts.length} ${teamStore.sidebarDrafts.length === 1 ? 'draft' : 'drafts'}`
      );
    }
    if (teamUnread) parts.push('new updates');
    return parts.join(', ');
  });

  const inboxTabLabel = $derived(
    store.inboxChats.length > 0
      ? `Inbox (${store.inboxChats.length} ${store.inboxChats.length === 1 ? 'draft' : 'drafts'} waiting)`
      : 'Inbox'
  );

  const sidebarTabs = $derived<TabItem<SidebarTab>[]>([
    { id: 'chats', label: 'Chats', title: 'Chats', icon: chatsTabIcon },
    {
      id: 'inbox',
      label: 'Inbox',
      title: inboxTabLabel,
      icon: inboxTabIcon,
      badge: store.inboxChats.length > 0 ? store.inboxChats.length : undefined,
      badgeTone: 'accent'
    },
    {
      id: 'team',
      label: 'Bots',
      title: teamTabLabel,
      icon: teamTabIcon,
      badge: teamStore.pendingCount > 0 ? teamStore.pendingCount : undefined,
      badgeTone: 'accent',
      dot: teamUnread
    }
  ]);

  function selectSidebarTab(tab: SidebarTab) {
    if (tab === 'team') {
      store.showTeamWorkspace();
      return;
    }
    if (tab === 'inbox') {
      store.showInboxTab();
      return;
    }
    store.sidebarTab = 'chats';
    store.showChatWorkspace();
  }

  $effect(() => {
    const handle = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(handle);
  });

  // The clicked toggle's layer turns inert, so hand focus to the other layer's toggle.
  async function toggleCollapsedFromButton() {
    onToggleCollapsed?.();
    await tick();
    document
      .querySelector<HTMLButtonElement>(
        `.sidebar.${collapsed ? 'rail' : 'full'} [data-sidebar-toggle]`
      )
      ?.focus();
  }

  const STATUS_MOVE_DURATION_MS = 280;
  const STATUS_MOVE_EASING = 'cubic-bezier(0.2, 0.8, 0.2, 1)';
  let activeStatusFlipAnims: Animation[] = [];
  let movingChatId = $state<string | null>(null);
  let statusFlipSeq = 0;
  let heldUnreadChatIds = $state<Set<string>>(new Set());

  const visibleChatIds = $derived.by(() => {
    const ids = new Set<string>();
    if (store.workspaceView === 'chat') {
      if (store.activeChatId) ids.add(store.activeChatId);
      if (store.splitChatId) ids.add(store.splitChatId);
    }
    return ids;
  });

  function isChatUnreadInStatusGroup(chat: Chat): boolean {
    if (
      isChatHeldInUnread({
        chatId: chat.id,
        heldUnreadChatIds,
        visibleChatIds,
        status: getChatStatus(chat.id)
      })
    ) {
      return true;
    }
    return store.activeChatId !== chat.id && store.isChatUnread(chat.id);
  }

  function getChatStatusBucket(chat: Chat): ChatStatusBucket {
    return deriveChatStatusBucket({
      status: getChatStatus(chat.id),
      isUnread: isChatUnreadInStatusGroup(chat)
    });
  }

  function holdUnreadChat(chat: Chat) {
    if (groupBy !== 'status' || showArchived) return;
    if (getChatStatusBucket(chat) !== 'unread') return;
    if (heldUnreadChatIds.has(chat.id)) return;
    const next = new Set(heldUnreadChatIds);
    next.add(chat.id);
    heldUnreadChatIds = next;
  }

  function cancelStatusFlipAnims() {
    for (const anim of activeStatusFlipAnims) anim.cancel();
    activeStatusFlipAnims = [];
  }

  async function withStatusMoveAnimation(action: () => void | Promise<unknown>) {
    const duration = ms(STATUS_MOVE_DURATION_MS);
    const shouldTrack =
      groupBy === 'status' && !showArchived && !collapsed && Boolean(scrollEl) && duration > 0;

    if (!shouldTrack) {
      await action();
      return;
    }

    const container = scrollEl!;
    const prevBuckets = new Map<string, ChatStatusBucket>();
    for (const c of listedChats) {
      prevBuckets.set(c.id, getChatStatusBucket(c));
    }
    const beforeItems = new Map<string, number>();
    for (const el of container.querySelectorAll<HTMLElement>('.sb-item[data-chat-id]')) {
      const id = el.dataset.chatId;
      if (id) beforeItems.set(id, el.getBoundingClientRect().top);
    }
    const beforeHeaders = new Map<string, number>();
    for (const el of container.querySelectorAll<HTMLElement>('.sb-section[data-group-key]')) {
      const key = el.dataset.groupKey;
      const hdr = el.querySelector<HTMLElement>('.sb-section-hdr');
      if (key && hdr) beforeHeaders.set(key, hdr.getBoundingClientRect().top);
    }

    const actionResult = action();
    await tick();

    const movedChat = listedChats.find((c) => {
      const prev = prevBuckets.get(c.id);
      return prev !== undefined && prev !== getChatStatusBucket(c);
    });
    if (movedChat && container.isConnected) {
      const seq = ++statusFlipSeq;
      cancelStatusFlipAnims();
      movingChatId = movedChat.id;

      const anims: Animation[] = [];
      const playFlip = (el: HTMLElement, dy: number) => {
        if (Math.abs(dy) < 0.5 || typeof el.animate !== 'function') return;
        anims.push(
          el.animate(
            [
              { transform: `translate3d(0, ${dy}px, 0)` },
              { transform: 'translate3d(0, 0, 0)' }
            ],
            { duration, easing: STATUS_MOVE_EASING }
          )
        );
      };

      for (const el of container.querySelectorAll<HTMLElement>('.sb-item[data-chat-id]')) {
        const id = el.dataset.chatId;
        const prevTop = id ? beforeItems.get(id) : undefined;
        if (prevTop === undefined) continue;
        playFlip(el, prevTop - el.getBoundingClientRect().top);
      }

      for (const el of container.querySelectorAll<HTMLElement>('.sb-section[data-group-key]')) {
        const key = el.dataset.groupKey;
        const hdr = el.querySelector<HTMLElement>('.sb-section-hdr');
        if (!key || !hdr) continue;
        const prevTop = beforeHeaders.get(key);
        if (prevTop !== undefined) {
          playFlip(hdr, prevTop - hdr.getBoundingClientRect().top);
        } else if (typeof hdr.animate === 'function') {
          anims.push(
            hdr.animate([{ opacity: 0 }, { opacity: 1 }], {
              duration: Math.round(duration * 0.7),
              easing: STATUS_MOVE_EASING
            })
          );
        }
      }

      activeStatusFlipAnims = anims;
      if (anims.length > 0) {
        void Promise.allSettled(anims.map((a) => a.finished)).then(() => {
          if (statusFlipSeq === seq) {
            activeStatusFlipAnims = [];
            movingChatId = null;
          }
        });
      } else {
        movingChatId = null;
      }
    }

    await actionResult;
  }

  function selectChatFromSidebar(chat: Chat) {
    void withStatusMoveAnimation(() => {
      holdUnreadChat(chat);
      return store.selectChat(chat.id);
    });
  }

  function toggleOpenBeside(chat: Chat) {
    if (store.splitChatId === chat.id) {
      void withStatusMoveAnimation(() => store.closeSplitView());
    } else {
      void withStatusMoveAnimation(() => {
        holdUnreadChat(chat);
        return store.openChatBeside(chat.id);
      });
    }
  }

  const waitingChatIds = $derived(
    collectChatIdsNeedingInput(store.pendingPermissions, store.pendingApprovals)
  );

  const mainChats = $derived(store.chats.filter((c) => !c.parent_chat_id));
  const activeChats = $derived(mainChats.filter((c) => !c.archived));
  const inboxChats = $derived(
    activeChats
      .filter((c) => c.inbox_state === 'pending')
      .sort((a, b) => chatTime(b) - chatTime(a))
  );
  // Bot Inbox chats live only in their own section until picked up.
  const listedChats = $derived(activeChats.filter((c) => c.inbox_state !== 'pending'));
  const pinnedChats = $derived(listedChats.filter((c) => c.pinned));
  const recentChats = $derived(listedChats.filter((c) => !c.pinned));
  const archivedChats = $derived(mainChats.filter((c) => Boolean(c.archived)));
  const ctxChat = $derived(
    ctxMenu ? (mainChats.find((c) => c.id === ctxMenu?.chatId) ?? null) : null
  );

  const groups = $derived.by<ChatGroup[]>(() => {
    if (showArchived) {
      return [{ key: 'archived', label: `Archived (${archivedChats.length})`, chats: archivedChats }];
    }
    return regularGroups();
  });

  function regularGroups(): ChatGroup[] {
    if (groupBy === 'status') {
      return groupChatsByStatus(listedChats, {
        getStatus: (chat) => getChatStatus(chat.id),
        isUnread: isChatUnreadInStatusGroup,
        getTime: chatTime
      }).map((g) => ({
        key: g.key,
        label: g.label,
        chats: g.chats,
        count: g.chats.length
      }));
    }
    if (groupBy === 'repo') {
      const byProject = new Map<string, Chat[]>();
      for (const chat of recentChats) {
        const key = chat.project_id ?? '';
        const list = byProject.get(key);
        if (list) list.push(chat);
        else byProject.set(key, [chat]);
      }
      const repoGroups: ChatGroup[] = [...byProject.entries()]
        .map(([projectId, chats]) => ({
          key: `repo-${projectId || 'none'}`,
          label: projectId
            ? (store.projects.find((p) => p.id === projectId)?.name ?? 'Unknown project')
            : 'No project',
          chats: [...chats].sort((a, b) => chatTime(b) - chatTime(a))
        }))
        .sort((a, b) => {
          if (a.key === 'repo-none') return 1;
          if (b.key === 'repo-none') return -1;
          return a.label.localeCompare(b.label);
        });
      return [{ key: 'pinned', label: 'Pinned', chats: pinnedChats }, ...repoGroups].filter(
        (g) => g.chats.length > 0
      );
    }
    const startOfToday = new Date(now);
    startOfToday.setHours(0, 0, 0, 0);
    const todayMs = startOfToday.getTime();
    const yesterdayMs = todayMs - DAY_MS;
    const today: Chat[] = [];
    const yesterday: Chat[] = [];
    const earlier: Chat[] = [];
    for (const chat of recentChats) {
      const t = chatTime(chat);
      if (t >= todayMs) today.push(chat);
      else if (t >= yesterdayMs) yesterday.push(chat);
      else earlier.push(chat);
    }
    return [
      { key: 'pinned', label: 'Pinned', chats: pinnedChats },
      { key: 'today', label: 'Today', chats: today },
      { key: 'yesterday', label: 'Yesterday', chats: yesterday },
      { key: 'earlier', label: 'Earlier', chats: earlier }
    ].filter((g) => g.chats.length > 0);
  }

  const orderedChatIds = $derived(
    groups.flatMap((g) => (isCollapsedGroup(g.key) ? [] : g.chats.map((c) => c.id)))
  );

  /** The one row that is reachable with Tab (roving tabindex). */
  const tabStopId = $derived.by(() => {
    if (focusedChatId && orderedChatIds.includes(focusedChatId)) return focusedChatId;
    if (store.activeChatId && orderedChatIds.includes(store.activeChatId)) return store.activeChatId;
    return orderedChatIds[0] ?? null;
  });

  const confirmingChat = $derived(
    confirmingDeleteId ? (mainChats.find((c) => c.id === confirmingDeleteId) ?? null) : null
  );

  const providerLabel = $derived(
    store.anyProviderAvailable ? 'Provider connected' : 'Setup needed'
  );

  const agentUpdate = $derived(
    deriveAgentUpdateDisplay(store.agentUpdates?.agents, store.updatingAgents)
  );

  const appUpdate = $derived(deriveAppUpdateDisplay(store.appUpdate));

  const devBackendUpdate = $derived.by(() => {
    const s = store.devBackendStatus;
    if (!s?.enabled || s.state === 'clean') return null;
    const busy = s.state === 'building' || s.state === 'reloading';
    const isError = s.state === 'error';
    const files = s.changedFiles.length > 0 ? s.changedFiles.join(', ') : 'backend source';
    const label =
      s.state === 'building'
        ? 'Building backend…'
        : s.state === 'reloading'
          ? 'Reloading backend…'
          : isError
            ? 'Backend build failed'
            : 'Backend update';
    const tooltip = isError
      ? `${s.error || 'Build failed'} — Click to retry`
      : busy
        ? `${label} (active chats will resume automatically)`
        : `Changed: ${files} — Click to rebuild, reload & continue active tasks`;
    return {
      state: s.state,
      busy,
      isError,
      label,
      tooltip,
      ariaLabel: `${label}. ${tooltip}`
    };
  });

  $effect(() => {
    if (showArchived && archivedChats.length === 0) {
      showArchived = false;
    }
  });

  $effect(() => {
    const listedIds = new Set(listedChats.map((c) => c.id));
    const pruned = pruneHeldUnreadChatIds(heldUnreadChatIds, {
      enabled: groupBy === 'status' && !showArchived,
      visibleChatIds,
      getStatus: (id) => getChatStatus(id),
      hasChat: (id) => listedIds.has(id)
    });
    if (pruned) {
      heldUnreadChatIds = pruned;
    }
  });

  function chatTime(chat: Chat): number {
    const t = Date.parse(chat.last_message_at || chat.updated_at || chat.created_at || '');
    return Number.isNaN(t) ? 0 : t;
  }

  function relativeTime(chat: Chat): { short: string; full: string; iso: string } | null {
    const t = chatTime(chat);
    if (!t) return null;
    const date = new Date(t);
    const full = date.toLocaleString();
    const iso = date.toISOString();
    const diff = Math.max(0, now - t);
    if (diff < 60_000) return { short: 'now', full, iso };
    if (diff < 3_600_000) return { short: `${Math.floor(diff / 60_000)}m`, full, iso };
    if (diff < DAY_MS) return { short: `${Math.floor(diff / 3_600_000)}h`, full, iso };
    if (diff < 7 * DAY_MS) return { short: `${Math.floor(diff / DAY_MS)}d`, full, iso };
    return {
      short: date.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }),
      full,
      iso
    };
  }

  function getChatStatus(chatId: string): ChatSessionStatus {
    return deriveChatSessionStatus({
      isStreaming: store.isChatStreaming(chatId),
      hasPendingInput: waitingChatIds.has(chatId)
    });
  }

  function chatButton(chatId: string): HTMLButtonElement | null {
    return scrollEl?.querySelector<HTMLButtonElement>(
      `.sb-chat-btn[data-chat-id="${CSS.escape(chatId)}"]`
    ) ?? null;
  }

  function focusChat(chatId: string | undefined) {
    if (!chatId) return;
    focusedChatId = chatId;
    chatButton(chatId)?.focus();
  }

  function startRename(chat: Chat) {
    confirmingDeleteId = null;
    renamingChatId = chat.id;
    renameDraft = chat.title;
  }

  async function finishRename(chatId: string, save: boolean, restoreFocus: boolean) {
    if (renamingChatId !== chatId) return;
    const val = renameDraft.trim();
    renamingChatId = null;
    if (restoreFocus) {
      await tick();
      focusChat(chatId);
    }
    if (save && val) {
      await store.renameChat(chatId, val);
    }
  }

  async function deleteAndFocusNext(chatId: string) {
    const idx = orderedChatIds.indexOf(chatId);
    const nextId = orderedChatIds[idx + 1] ?? orderedChatIds[idx - 1];
    await store.deleteChat(chatId);
    await tick();
    focusChat(nextId);
  }

  async function handlePermanentDelete(chatId: string) {
    if (confirmingDeleteId !== chatId) {
      confirmingDeleteId = chatId;
      return;
    }
    confirmingDeleteId = null;
    await deleteAndFocusNext(chatId);
  }

  function disarmDeleteOnFocusOut(chatId: string, e: FocusEvent) {
    if (confirmingDeleteId !== chatId) return;
    const row = e.currentTarget as HTMLElement;
    if (e.relatedTarget instanceof Node && row.contains(e.relatedTarget)) return;
    confirmingDeleteId = null;
  }

  function handleRowKeydown(chat: Chat, e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const target = e.target as HTMLElement;
    const row = e.currentTarget as HTMLElement;
    const onChatBtn = target.classList.contains('sb-chat-btn');
    const idx = orderedChatIds.indexOf(chat.id);
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault();
        focusChat(orderedChatIds[Math.min(idx + 1, orderedChatIds.length - 1)]);
        break;
      case 'ArrowUp':
        e.preventDefault();
        focusChat(orderedChatIds[Math.max(idx - 1, 0)]);
        break;
      case 'Home':
        e.preventDefault();
        focusChat(orderedChatIds[0]);
        break;
      case 'End':
        e.preventDefault();
        focusChat(orderedChatIds.at(-1));
        break;
      case 'ArrowRight':
      case 'ArrowLeft': {
        e.preventDefault();
        const items = [
          ...row.querySelectorAll<HTMLButtonElement>('.sb-chat-btn, .sb-mini-btn:not(:disabled)')
        ];
        const pos = items.indexOf(target as HTMLButtonElement);
        const next = e.key === 'ArrowRight' ? pos + 1 : pos - 1;
        items[Math.max(0, Math.min(items.length - 1, next))]?.focus();
        break;
      }
      case 'ContextMenu':
        e.preventDefault();
        openContextMenuFromKeyboard(chat, target);
        break;
      case 'F10':
        if (e.shiftKey) {
          e.preventDefault();
          openContextMenuFromKeyboard(chat, target);
        }
        break;
      case 'F2':
        if (!chat.archived) {
          e.preventDefault();
          startRename(chat);
        }
        break;
      case 'Escape':
        if (!onChatBtn || confirmingDeleteId === chat.id) {
          e.preventDefault();
          e.stopPropagation();
          confirmingDeleteId = null;
          focusChat(chat.id);
        }
        break;
    }
  }

  function openContextMenu(chat: Chat, x: number, y: number, returnFocus: HTMLElement | null) {
    confirmingDeleteId = null;
    ctxMenu = { seq: ++ctxMenuSeq, chatId: chat.id, x, y, confirmingDelete: false, returnFocus };
  }

  function openContextMenuFromKeyboard(chat: Chat, target: HTMLElement) {
    const rect = target.getBoundingClientRect();
    openContextMenu(chat, rect.left + 24, rect.bottom, chatButton(chat.id));
  }

  function handleRowContextMenu(chat: Chat, e: MouseEvent) {
    if (renamingChatId === chat.id) return;
    e.preventDefault();
    openContextMenu(chat, e.clientX, e.clientY, chatButton(chat.id));
  }

  function closeContextMenu(restoreFocus = true) {
    const focusTarget = ctxMenu?.returnFocus ?? null;
    ctxMenu = null;
    if (restoreFocus && focusTarget?.isConnected) focusTarget.focus();
  }

  async function runContextAction(action: ChatContextAction) {
    const chat = ctxChat;
    if (!chat) return;
    if (action === 'delete' && !ctxMenu?.confirmingDelete) {
      ctxMenu = ctxMenu ? { ...ctxMenu, confirmingDelete: true } : null;
      return;
    }
    closeContextMenu(action !== 'delete');
    if (action === 'beside') toggleOpenBeside(chat);
    else if (action === 'pin') await store.togglePinChat(chat.id);
    else if (action === 'rename') startRename(chat);
    else if (action === 'archive') await store.archiveChat(chat.id);
    else if (action === 'restore') await store.unarchiveChat(chat.id);
    else await deleteAndFocusNext(chat.id);
  }
</script>

{#snippet chatsTabIcon()}
  <MessageSquare size={15} aria-hidden="true" />
{/snippet}

{#snippet inboxTabIcon()}
  <Inbox size={15} aria-hidden="true" />
{/snippet}

{#snippet teamTabIcon()}
  <Bot size={15} aria-hidden="true" />
{/snippet}

<SidebarRail
  {collapsed}
  {pinnedChats}
  inboxCount={inboxChats.length}
  {inboxTabLabel}
  {teamView}
  {teamUnread}
  {teamTabLabel}
  {providerLabel}
  {agentUpdate}
  isMac={IS_MAC}
  {getChatStatus}
  onToggleCollapsed={() => void toggleCollapsedFromButton()}
  onOpenInbox={() => {
    store.showInboxTab();
    if (collapsed) void toggleCollapsedFromButton();
  }}
/>

<aside class="sidebar full" class:layer-hidden={collapsed} inert={collapsed} aria-label="Sidebar">
  <div class="sb-top">
    <div class="sb-tabs">
      <Tabs
        tabs={sidebarTabs}
        active={store.sidebarTab}
        onSelect={selectSidebarTab}
        ariaLabel="Sidebar sections"
        idPrefix={TABS_ID_PREFIX}
        variant="segmented"
        iconOnly
        fill
      />
    </div>
    <IconButton
      ariaLabel="Collapse sidebar"
      title={`Collapse sidebar (${MOD}B)`}
      data-sidebar-toggle
      aria-expanded="true"
      onclick={() => void toggleCollapsedFromButton()}
    >
      <PanelLeftClose size={15} aria-hidden="true" />
    </IconButton>
  </div>

  {#if store.sidebarTab === 'chats'}
  <div
    id={tabPanelId(TABS_ID_PREFIX, 'chats')}
    class="sb-panel"
    role="tabpanel"
    aria-labelledby={tabId(TABS_ID_PREFIX, 'chats')}
  >
    <div class="sb-actions">
      <Button
        class="sb-new-btn"
        title={`New chat (${MOD}N)`}
        aria-keyshortcuts={IS_MAC ? 'Meta+N' : 'Control+N'}
        onclick={() => void withStatusMoveAnimation(() => store.newChat())}
      >
        <Plus size={14} aria-hidden="true" />
        <span>New chat</span>
      </Button>
      <IconButton
        ariaLabel="Search chats"
        title={`Search chats (${MOD}K)`}
        aria-keyshortcuts={IS_MAC ? 'Meta+K' : 'Control+K'}
        onclick={() => (store.searchOpen = true)}
      >
        <Search size={15} aria-hidden="true" />
      </IconButton>
    </div>

    <nav class="sb-scroll" aria-label="Chats" bind:this={scrollEl}>
      {#if store.runningChats.length > 0 && !showArchived && groupBy !== 'status'}
        <SidebarRunningSection />
      {/if}

      <SidebarClaudeDesktopSection {showArchived} />

      {#if !showArchived}
        <div class="sb-list-tools">
          <SegmentedControl
            options={GROUP_BY_OPTIONS}
            value={groupBy}
            onChange={setGroupBy}
            ariaLabel="Group chats by"
            role="group"
            size="xs"
          />
          {#if archivedChats.length > 0}
            <Button
              variant="ghost"
              size="xs"
              title="View archived chats"
              onclick={() => (showArchived = true)}
            >
              Archived ({archivedChats.length})
            </Button>
          {/if}
        </div>
      {/if}

      {#if groups.length === 0}
        {#if showArchived}
          <EmptyState compact title="No archived chats" />
        {:else}
          <EmptyState
            compact
            title="Your chats will live here"
            description="Start a conversation and it'll show up in this list."
          >
            {#snippet actions()}
              <Button
                aria-keyshortcuts={IS_MAC ? 'Meta+N' : 'Control+N'}
                onclick={() => store.newChat()}
              >
                <Plus size={14} aria-hidden="true" />
                <span>New chat</span>
              </Button>
            {/snippet}
          </EmptyState>
        {/if}
      {/if}

      {#each groups as group (group.key)}
        {@const archived = group.key === 'archived'}
        <section
          class="sb-section"
          data-group-key={group.key}
          aria-labelledby={`sb-group-${group.key}`}
        >
          <div class="sb-section-hdr">
            {#if group.key === 'inbox'}
              <h2 class="sb-section-label sb-inbox-label" id="sb-group-inbox">
                <button
                  type="button"
                  class="sb-section-toggle"
                  aria-expanded={!inboxCollapsed}
                  aria-controls="sb-inbox-list"
                  onclick={toggleInboxCollapsed}
                >
                  <ChevronDown
                    size={12}
                    aria-hidden="true"
                    class={inboxCollapsed ? 'sb-chevron collapsed' : 'sb-chevron'}
                  />
                  <Inbox size={12} aria-hidden="true" />
                  <span>Bot Inbox</span>
                </button>
                <Badge tone="accent" size="xs" pill>
                  {group.chats.length}
                  <span class="sr-only">{group.chats.length === 1 ? 'chat' : 'chats'} waiting</span>
                </Badge>
              </h2>
            {:else if group.key === 'pinned'}
              <h2 class="sb-section-label" id="sb-group-pinned">
                <button
                  type="button"
                  class="sb-section-toggle"
                  aria-expanded={!pinnedCollapsed}
                  aria-controls="sb-pinned-list"
                  onclick={togglePinnedCollapsed}
                >
                  <ChevronDown
                    size={12}
                    aria-hidden="true"
                    class={pinnedCollapsed ? 'sb-chevron collapsed' : 'sb-chevron'}
                  />
                  <span>Pinned</span>
                  {#if pinnedCollapsed}
                    <span class="sb-section-count">{group.chats.length}</span>
                  {/if}
                </button>
              </h2>
            {:else}
              <h2 class="sb-section-label" id={`sb-group-${group.key}`}>
                {group.label}
                {#if group.count !== undefined}
                  <span class="sb-section-count">{group.count}</span>
                {/if}
              </h2>
            {/if}
            {#if archived}
              <Button variant="ghost" size="xs" active onclick={() => (showArchived = false)}>
                Back
              </Button>
            {/if}
          </div>
          <ul
            class="sb-list"
            role="list"
            id={group.key === 'pinned'
              ? 'sb-pinned-list'
              : group.key === 'inbox'
                ? 'sb-inbox-list'
                : undefined}
            hidden={isCollapsedGroup(group.key)}
          >
            {#each group.chats as chat (chat.id)}
              {@const active = store.activeChatId === chat.id}
              {@const confirming = confirmingDeleteId === chat.id}
              {@const inbox = group.key === 'inbox'}
              <SidebarChatRow
                {chat}
                {archived}
                {active}
                inboxBot={inbox ? resolveInboxBot(chat.created_by, teamStore.personas) : null}
                {inbox}
                status={getChatStatus(chat.id)}
                gitStatus={store.chatGitStatus[chat.id] ?? null}
                unread={!active && store.isChatUnread(chat.id)}
                attention={swarmStore.attentionCountForChat(chat.id)}
                beside={store.splitChatId === chat.id}
                hideStatusIndicators={!archived && !inbox && groupBy === 'status'}
                time={relativeTime(chat)}
                tabStop={tabStopId === chat.id}
                moving={movingChatId === chat.id}
                renaming={renamingChatId === chat.id}
                bind:renameDraft
                confirmingDelete={confirming}
                onSelect={() => selectChatFromSidebar(chat)}
                onFocus={() => (focusedChatId = chat.id)}
                onKeydown={(e) => handleRowKeydown(chat, e)}
                onContextMenu={(e) => handleRowContextMenu(chat, e)}
                onFocusOut={(e) => disarmDeleteOnFocusOut(chat.id, e)}
                onMouseLeave={() => {
                  if (confirming) confirmingDeleteId = null;
                }}
                onFinishRename={(save, restoreFocus) => void finishRename(chat.id, save, restoreFocus)}
                onStartRename={() => startRename(chat)}
                onToggleBeside={() => toggleOpenBeside(chat)}
                onTogglePin={() => void store.togglePinChat(chat.id)}
                onArchive={() => void store.archiveChat(chat.id)}
                onRestore={() => void store.unarchiveChat(chat.id)}
                onAcceptInbox={() => void store.acceptInboxChat(chat.id)}
                onDismissInbox={() => void store.dismissInboxChat(chat.id)}
                onPermanentDelete={() => void handlePermanentDelete(chat.id)}
              />
            {/each}
          </ul>
        </section>
      {/each}
    </nav>

    <span id="sb-row-hint" class="sr-only">
      Right Arrow for row actions, F2 to rename, Shift+F10 for more options.
    </span>
    <div class="sr-only" aria-live="polite">
      {confirmingChat
        ? `Press delete again to permanently delete ${confirmingChat.title}. Press Escape to cancel.`
        : ''}
    </div>
  </div>
  {:else if store.sidebarTab === 'inbox'}
    <SidebarInboxTab
      id={tabPanelId(TABS_ID_PREFIX, 'inbox')}
      labelledBy={tabId(TABS_ID_PREFIX, 'inbox')}
    />
  {:else}
    <SidebarTeamTab
      id={tabPanelId(TABS_ID_PREFIX, 'team')}
      labelledBy={tabId(TABS_ID_PREFIX, 'team')}
    />
  {/if}

  <div class="sb-footer">
    {#if appUpdate}
      <button
        type="button"
        class="sb-update-btn"
        class:updating={appUpdate.busy}
        class:sb-update-error={appUpdate.isError}
        disabled={appUpdate.busy}
        aria-busy={appUpdate.busy}
        aria-label={appUpdate.ariaLabel}
        title={appUpdate.tooltip}
        onclick={() => void store.runAppUpdateAction()}
      >
        <span class="sb-update-icons" aria-hidden="true">
          {#if appUpdate.isError}
            <AlertTriangle size={13} class="sb-update-error-icon" />
          {:else}
            <Download size={13} />
          {/if}
        </span>
        <span class="sb-update-label">{appUpdate.label}</span>
        {#if appUpdate.busy}
          <Loader2 size={13} class="sb-update-spin" aria-hidden="true" />
        {:else}
          <ArrowUpCircle size={13} class="sb-update-arrow" aria-hidden="true" />
        {/if}
      </button>
    {/if}
    {#if devBackendUpdate}
      <button
        type="button"
        class="sb-update-btn"
        class:updating={devBackendUpdate.busy}
        class:sb-update-error={devBackendUpdate.isError}
        disabled={devBackendUpdate.busy}
        aria-busy={devBackendUpdate.busy}
        aria-label={devBackendUpdate.ariaLabel}
        title={devBackendUpdate.tooltip}
        onclick={() => void store.reloadDevBackend()}
      >
        <span class="sb-update-icons" aria-hidden="true">
          {#if devBackendUpdate.isError}
            <AlertTriangle size={13} class="sb-update-error-icon" />
          {:else}
            <RefreshCw size={13} />
          {/if}
        </span>
        <span class="sb-update-label">{devBackendUpdate.label}</span>
        {#if devBackendUpdate.busy}
          <Loader2 size={13} class="sb-update-spin" aria-hidden="true" />
        {:else}
          <ArrowUpCircle size={13} class="sb-update-arrow" aria-hidden="true" />
        {/if}
      </button>
    {/if}
    {#if agentUpdate}
      <button
        type="button"
        class="sb-update-btn"
        class:updating={store.updatingAgents}
        disabled={store.updatingAgents}
        aria-busy={store.updatingAgents}
        aria-label={agentUpdate.ariaLabel}
        title={agentUpdate.tooltip}
        onclick={() => void store.updateOutdatedAgents()}
      >
        <span class="sb-update-icons" aria-hidden="true">
          {#each agentUpdate.brands as brand (brand)}
            <BrandLogo {brand} size={13} />
          {/each}
        </span>
        <span class="sb-update-label">{agentUpdate.label}</span>
        {#if store.updatingAgents}
          <Loader2 size={13} class="sb-update-spin" aria-hidden="true" />
        {:else}
          <ArrowUpCircle size={13} class="sb-update-arrow" aria-hidden="true" />
        {/if}
      </button>
    {/if}
    <button
      type="button"
      class="sb-settings-btn"
      onclick={() => (store.settingsOpen = true)}
      title={`Settings (${MOD},)`}
      aria-keyshortcuts={IS_MAC ? 'Meta+,' : 'Control+,'}
    >
      <Settings size={15} aria-hidden="true" />
      <span>Settings</span>
      <span class="sb-status-chip" class:online={store.anyProviderAvailable}>
        <span class="status-dot" aria-hidden="true"></span>
        <span>{store.anyProviderAvailable ? 'Connected' : 'Setup needed'}</span>
      </span>
    </button>
  </div>
</aside>

{#if ctxMenu && ctxChat}
  {#key ctxMenu.seq}
    <SidebarChatContextMenu
      chat={ctxChat}
      x={ctxMenu.x}
      y={ctxMenu.y}
      active={store.activeChatId === ctxChat.id}
      beside={store.splitChatId === ctxChat.id}
      confirmingDelete={ctxMenu.confirmingDelete}
      onAction={(action) => void runContextAction(action)}
      onClose={closeContextMenu}
    />
  {/key}
{/if}

<style>
  /* Absolutely stacked with SidebarRail's layer inside App's clipping .sidebar-slot; the full layer
     keeps its own width during collapse so the grid track shrinking never reflows its content. */
  .sidebar {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    width: var(--sidebar-w, 248px);
    display: flex;
    flex-direction: column;
    background: var(--bg-sidebar);
    padding: 4px 10px 10px;
    gap: 10px;
    overflow: hidden;
    user-select: none;
    transition:
      opacity var(--dur-slow, 280ms) var(--ease-in-out),
      transform var(--dur-slow, 280ms) var(--ease-in-out);
  }

  .sidebar.layer-hidden {
    opacity: 0;
    pointer-events: none;
    transform: translateX(-16px);
  }

  @media (prefers-reduced-motion: reduce) {
    .sidebar {
      transition: none;
    }
  }

  .sb-top {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px;
    -webkit-app-region: no-drag;
  }

  .sb-tabs {
    flex: 1;
    min-width: 0;
  }

  .sb-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sb-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px;
  }

  .sb-actions :global(.sb-new-btn) {
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }

  .sb-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-right: 2px;
  }

  .sb-list-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 6px;
    padding: 0 4px;
    margin-bottom: -4px;
  }

  .sb-section {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .sb-section-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 4px 8px 2px;
  }

  .sb-section-label {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .sb-inbox-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--accent-text);
  }

  .sb-section-count {
    margin-left: 2px;
    font-weight: 500;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
  }

  .sb-section-toggle {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin: 0 -4px;
    padding: 1px 4px;
    border-radius: 5px;
    color: inherit;
    font: inherit;
    text-transform: inherit;
    letter-spacing: inherit;
  }

  .sb-section-toggle:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-secondary);
  }

  .sb-section-toggle:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-section-toggle :global(.sb-chevron) {
    flex: none;
    transition: transform var(--dur-base, 180ms) var(--ease-in-out);
  }

  .sb-section-toggle :global(.sb-chevron.collapsed) {
    transform: rotate(-90deg);
  }

  @media (prefers-reduced-motion: reduce) {
    .sb-section-toggle :global(.sb-chevron) {
      transition: none;
    }
  }

  .sb-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sb-list[hidden] {
    display: none;
  }

  .sb-footer {
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .sb-update-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 10px;
    border-radius: 8px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    transition:
      background var(--dur-fast, 100ms) var(--ease-out),
      border-color var(--dur-fast, 100ms) var(--ease-out);
  }

  .sb-update-btn:hover:not(:disabled) {
    background: var(--bg-surface-hover);
    border-color: var(--accent-border);
  }

  .sb-update-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-update-btn:disabled {
    cursor: default;
    opacity: 0.85;
  }

  .sb-update-icons {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .sb-update-label {
    flex: 1;
    min-width: 0;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sb-update-btn :global(.sb-update-arrow),
  .sb-update-btn :global(.sb-update-spin) {
    flex-shrink: 0;
    color: var(--accent-text);
  }

  .sb-update-btn.sb-update-error {
    border-color: var(--danger);
  }

  .sb-update-btn :global(.sb-update-error-icon) {
    color: var(--danger);
  }

  .sb-update-btn :global(.sb-update-spin) {
    animation: sb-update-rotate var(--dur-spin, 1s) linear infinite;
  }

  @keyframes sb-update-rotate {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sb-update-btn {
      transition: none;
    }
    .sb-update-btn :global(.sb-update-spin) {
      animation: none;
    }
  }

  .sb-settings-btn {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
  }

  .sb-settings-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-settings-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-status-chip {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--warning-soft);
    color: var(--warning);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
  }

  .sb-status-chip.online {
    background: transparent;
    color: var(--text-muted);
  }

  .status-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warning);
  }

  .sb-status-chip.online .status-dot {
    background: var(--success);
  }
</style>
