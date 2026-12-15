<script lang="ts">
  import { tick, untrack } from 'svelte';
  import {
    Plus,
    Search,
    Settings,
    Pin,
    Archive,
    ArchiveRestore,
    Trash2,
    Pencil,
    PanelLeftClose,
    PanelLeftOpen,
    Users,
    Play,
    Cloud,
    Laptop,
    UserPlus,
    Network,
    ChevronDown,
    ChevronRight,
    Columns2
  } from 'lucide-svelte';
  import ChatStatusIcon from './ChatStatusIcon.svelte';
  import RobotAvatar from './RobotAvatar.svelte';
  import { teamStore } from '../stores/team.svelte';
  import {
    PERSONA_HEALTH_LABELS,
    personaHealth,
    personaRuntimeDescription,
    personaRuntimeLabel
  } from '../teamDisplay';
  import type { SidebarTab } from '../uiState';
  import type { TeamPersona } from '../teamTypes';
  import {
    collectChatIdsNeedingInput,
    deriveChatSessionStatus,
    deriveChatStatusBucket,
    groupChatsByStatus,
    type ChatSessionStatus,
    type ChatStatusBucket
  } from '../chatStatus';
  import { ms } from '../motion';
  import { store } from '../stores/app.svelte';
  import { swarmStore } from '../stores/swarm.svelte';
  import { registerEscapeLayer } from '../escapeStack';
  import { listenOutsideClick } from '../outsideClick';
  import type { Chat, RunningChatEntry } from '../types';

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
  let tablistEl = $state<HTMLDivElement | null>(null);
  let teamListEl = $state<HTMLUListElement | null>(null);
  let focusedTeamId = $state<string | null>(null);
  let groupBy = $state<SidebarGroupBy>(readGroupBy());
  let pinnedCollapsed = $state(readStorage(PINNED_COLLAPSED_KEY) === '1');
  let railTip = $state<{ text: string; x: number; y: number } | null>(null);

  interface ChatContextMenu {
    chatId: string;
    x: number;
    y: number;
    confirmingDelete: boolean;
    returnFocus: HTMLElement | null;
  }
  let ctxMenu = $state<ChatContextMenu | null>(null);
  let ctxMenuEl = $state<HTMLDivElement | null>(null);

  function togglePinnedCollapsed() {
    pinnedCollapsed = !pinnedCollapsed;
    writeStorage(PINNED_COLLAPSED_KEY, pinnedCollapsed ? '1' : '0');
  }

  function setGroupBy(mode: SidebarGroupBy) {
    cancelStatusFlipAnims();
    movingChatId = null;
    groupBy = mode;
    writeStorage(GROUP_BY_KEY, mode);
  }

  const SIDEBAR_TABS: { id: SidebarTab; label: string }[] = [
    { id: 'chats', label: 'Chats' },
    { id: 'team', label: 'Bots' }
  ];

  const teamView = $derived(store.workspaceView === 'team');
  const teamUnread = $derived(!teamView && teamStore.hasUnread);
  const teamTabLabel = $derived.by(() => {
    const parts = ['Bots'];
    if (teamStore.pendingCount > 0) parts.push(`${teamStore.pendingCount} pending`);
    if (teamUnread) parts.push('new messages');
    return parts.join(', ');
  });
  const isRemoteBrain = $derived(teamStore.brainConfig.mode === 'remote');
  const brainTone = $derived.by((): 'ok' | 'warn' | 'bad' => {
    const status = teamStore.connectionStatus;
    if (status === 'connected') return 'ok';
    if (status === 'connecting') return 'warn';
    if (status === 'error') return 'bad';
    return isRemoteBrain ? 'bad' : 'ok';
  });

  function selectSidebarTab(tab: SidebarTab) {
    if (tab === 'team') {
      store.openTeam(teamStore.selectedPersona);
      return;
    }
    store.sidebarTab = 'chats';
    store.showChatWorkspace();
  }

  function handleSidebarTabKeydown(e: KeyboardEvent, idx: number) {
    let nextIdx = idx;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % SIDEBAR_TABS.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + SIDEBAR_TABS.length) % SIDEBAR_TABS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = SIDEBAR_TABS.length - 1;
    else return;
    e.preventDefault();
    selectSidebarTab(SIDEBAR_TABS[nextIdx].id);
    tablistEl?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[nextIdx]?.focus();
  }

  type BotFilter = 'all' | 'active' | 'running' | 'pending' | 'failed' | 'paused';
  const BOT_FILTERS: { id: BotFilter; label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'active', label: 'Active' },
    { id: 'running', label: 'Running' },
    { id: 'pending', label: 'Pending' },
    { id: 'failed', label: 'Failed' },
    { id: 'paused', label: 'Paused' }
  ];
  let botFilter = $state<BotFilter>('all');

  function matchesBotFilter(persona: TeamPersona, filter: BotFilter): boolean {
    switch (filter) {
      case 'all':
        return true;
      case 'active':
        return persona.enabled;
      case 'running':
        return teamStore.isPersonaRunning(persona.id);
      case 'pending':
        return teamStore.pendingCountByPersona(persona.id) > 0;
      case 'failed':
        return Boolean(persona.lastError);
      case 'paused':
        return !persona.enabled;
    }
  }

  // Bots have no project scope yet, so pills filter by state. Empty filters are hidden to keep
  // the row to one line, but the selected one stays put so it can't vanish under the cursor.
  const visibleBotFilters = $derived(
    BOT_FILTERS.filter(
      (f) => f.id === 'all' || f.id === botFilter || teamStore.personas.some((p) => matchesBotFilter(p, f.id))
    )
  );
  const filteredPersonas = $derived(teamStore.personas.filter((p) => matchesBotFilter(p, botFilter)));

  const teamIds = $derived(['all', ...filteredPersonas.map((p) => p.id)]);
  /** The one Bots row that is reachable with Tab (roving tabindex). */
  const teamTabStopId = $derived.by(() => {
    if (focusedTeamId && teamIds.includes(focusedTeamId)) return focusedTeamId;
    const selected = teamView ? teamStore.selectedPersona : null;
    if (selected && teamIds.includes(selected)) return selected;
    return 'all';
  });

  function handleTeamListKeydown(e: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const buttons = Array.from(teamListEl?.querySelectorAll<HTMLButtonElement>('.sb-team-btn') ?? []);
    const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (idx === -1) return;
    e.preventDefault();
    let nextIdx = idx;
    if (e.key === 'ArrowDown') nextIdx = Math.min(idx + 1, buttons.length - 1);
    else if (e.key === 'ArrowUp') nextIdx = Math.max(idx - 1, 0);
    else if (e.key === 'Home') nextIdx = 0;
    else nextIdx = buttons.length - 1;
    buttons[nextIdx]?.focus();
  }

  function openBrainSettings() {
    store.settingsTab = 'brain';
    store.settingsOpen = true;
  }

  async function runTeamCheck() {
    if (teamStore.isAnyRunning) return;
    try {
      await teamStore.runAllPersonas();
    } catch (err) {
      store.showToast(err instanceof Error && err.message ? err.message : 'Bot check failed', {
        variant: 'error'
      });
    }
  }

  $effect(() => {
    const handle = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(handle);
  });

  const hasRunning = $derived(store.runningChats.length > 0);
  let runningNow = $state(Date.now());

  // One shared 1s ticker, alive only while something is running.
  $effect(() => {
    if (!hasRunning) return;
    runningNow = Date.now();
    const handle = setInterval(() => (runningNow = Date.now()), 1000);
    return () => clearInterval(handle);
  });

  function formatElapsed(startedAt: number): string {
    if (!startedAt) return '';
    const totalSec = Math.max(0, Math.floor((runningNow - startedAt) / 1000));
    if (totalSec < 60) return `${totalSec}s`;
    const min = Math.floor(totalSec / 60);
    if (min < 60) return `${min}m ${String(totalSec % 60).padStart(2, '0')}s`;
    return `${Math.floor(min / 60)}h ${String(min % 60).padStart(2, '0')}m`;
  }

  function runningLabel(entry: RunningChatEntry): string {
    const state = entry.status === 'needs_input' ? 'needs your input' : 'running';
    return `${entry.chat.title || 'New chat'}, ${state}${entry.projectName ? `, in ${entry.projectName}` : ''}`;
  }

  function showRailTip(e: Event) {
    const target = (e.target as HTMLElement | null)?.closest<HTMLElement>('[data-tip]');
    if (!target) return;
    if (e.type === 'focusin' && !target.matches(':focus-visible')) return;
    const rect = target.getBoundingClientRect();
    railTip = { text: target.dataset.tip ?? '', x: rect.right + 8, y: rect.top + rect.height / 2 };
  }

  function hideRailTip(e: Event) {
    const from = (e.target as HTMLElement | null)?.closest('[data-tip]');
    const to = ((e as FocusEvent | PointerEvent).relatedTarget as HTMLElement | null)?.closest?.(
      '[data-tip]'
    );
    if (from && from === to) return;
    railTip = null;
  }

  $effect(() => {
    if (!collapsed) railTip = null;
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

  function getChatStatusBucket(chat: Chat): ChatStatusBucket {
    return deriveChatStatusBucket({
      status: getChatStatus(chat.id),
      isUnread: store.activeChatId !== chat.id && store.isChatUnread(chat.id)
    });
  }

  function cancelStatusFlipAnims() {
    for (const anim of activeStatusFlipAnims) anim.cancel();
    activeStatusFlipAnims = [];
  }

  async function withStatusMoveAnimation(chat: Chat, action: () => void | Promise<unknown>) {
    const duration = ms(STATUS_MOVE_DURATION_MS);
    const shouldTrack =
      groupBy === 'status' && !showArchived && !collapsed && Boolean(scrollEl) && duration > 0;

    if (!shouldTrack) {
      await action();
      return;
    }

    const container = scrollEl!;
    const prevBucket = getChatStatusBucket(chat);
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

    const nextBucket = getChatStatusBucket(chat);
    if (nextBucket !== prevBucket && container.isConnected) {
      const seq = ++statusFlipSeq;
      cancelStatusFlipAnims();
      movingChatId = chat.id;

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

  function toggleOpenBeside(chat: Chat) {
    if (store.splitChatId === chat.id) store.closeSplitView();
    else void withStatusMoveAnimation(chat, () => store.openChatBeside(chat.id));
  }

  const waitingChatIds = $derived(
    collectChatIdsNeedingInput(store.pendingPermissions, store.pendingApprovals)
  );

  const mainChats = $derived(store.chats.filter((c) => !c.parent_chat_id));
  const activeChats = $derived(mainChats.filter((c) => !c.archived));
  const pinnedChats = $derived(activeChats.filter((c) => c.pinned));
  const recentChats = $derived(activeChats.filter((c) => !c.pinned));
  const archivedChats = $derived(mainChats.filter((c) => Boolean(c.archived)));
  const ctxChat = $derived(
    ctxMenu ? (mainChats.find((c) => c.id === ctxMenu?.chatId) ?? null) : null
  );

  const groups = $derived.by<ChatGroup[]>(() => {
    if (showArchived) {
      return [{ key: 'archived', label: `Archived (${archivedChats.length})`, chats: archivedChats }];
    }
    if (groupBy === 'status') {
      return groupChatsByStatus(activeChats, {
        getStatus: (chat) => getChatStatus(chat.id),
        isUnread: (chat) => store.activeChatId !== chat.id && store.isChatUnread(chat.id),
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
  });

  const orderedChatIds = $derived(
    groups.flatMap((g) => (g.key === 'pinned' && pinnedCollapsed ? [] : g.chats.map((c) => c.id)))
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

  $effect(() => {
    if (showArchived && archivedChats.length === 0) {
      showArchived = false;
    }
  });

  function chatTime(chat: Chat): number {
    const t = Date.parse(chat.last_message_at || chat.updated_at || chat.created_at || '');
    return Number.isNaN(t) ? 0 : t;
  }

  function relativeTime(chat: Chat): { short: string; full: string } | null {
    const t = chatTime(chat);
    if (!t) return null;
    const date = new Date(t);
    const full = date.toLocaleString();
    const diff = Math.max(0, now - t);
    if (diff < 60_000) return { short: 'now', full };
    if (diff < 3_600_000) return { short: `${Math.floor(diff / 60_000)}m`, full };
    if (diff < DAY_MS) return { short: `${Math.floor(diff / 3_600_000)}h`, full };
    if (diff < 7 * DAY_MS) return { short: `${Math.floor(diff / DAY_MS)}d`, full };
    return { short: date.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }), full };
  }

  function getChatStatus(chatId: string): ChatSessionStatus {
    return deriveChatSessionStatus({
      isStreaming: store.isChatStreaming(chatId),
      hasPendingInput: waitingChatIds.has(chatId)
    });
  }

  function focusAndSelect(node: HTMLInputElement) {
    requestAnimationFrame(() => {
      node.focus();
      node.select();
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

  async function handlePermanentDelete(chatId: string) {
    if (confirmingDeleteId !== chatId) {
      confirmingDeleteId = chatId;
      return;
    }
    confirmingDeleteId = null;
    const idx = orderedChatIds.indexOf(chatId);
    const nextId = orderedChatIds[idx + 1] ?? orderedChatIds[idx - 1];
    await store.deleteChat(chatId);
    await tick();
    focusChat(nextId);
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

  async function openContextMenu(chat: Chat, x: number, y: number, returnFocus: HTMLElement | null) {
    confirmingDeleteId = null;
    ctxMenu = { chatId: chat.id, x, y, confirmingDelete: false, returnFocus };
    await tick();
    if (!ctxMenuEl) return;
    const rect = ctxMenuEl.getBoundingClientRect();
    const pad = 8;
    const left = Math.max(pad, Math.min(x, window.innerWidth - rect.width - pad));
    const top = Math.max(pad, Math.min(y, window.innerHeight - rect.height - pad));
    if (ctxMenu && (left !== x || top !== y)) ctxMenu = { ...ctxMenu, x: left, y: top };
    ctxMenuEl.querySelector<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')?.focus();
  }

  function openContextMenuFromKeyboard(chat: Chat, target: HTMLElement) {
    const rect = target.getBoundingClientRect();
    void openContextMenu(chat, rect.left + 24, rect.bottom, chatButton(chat.id));
  }

  function handleRowContextMenu(chat: Chat, e: MouseEvent) {
    if (renamingChatId === chat.id) return;
    e.preventDefault();
    void openContextMenu(chat, e.clientX, e.clientY, chatButton(chat.id));
  }

  function closeContextMenu(restoreFocus = true) {
    const focusTarget = ctxMenu?.returnFocus ?? null;
    ctxMenu = null;
    if (restoreFocus && focusTarget?.isConnected) focusTarget.focus();
  }

  $effect(() => {
    if (!ctxMenu) return;
    return untrack(() => {
      const unregisterEscape = registerEscapeLayer('sidebar-chat-context-menu', () => {
        closeContextMenu();
      });
      const unlistenOutside = listenOutsideClick(
        () => [ctxMenuEl],
        () => closeContextMenu(false)
      );
      return () => {
        unregisterEscape();
        unlistenOutside();
      };
    });
  });

  function handleContextMenuKeydown(e: KeyboardEvent) {
    const items = [
      ...(ctxMenuEl?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not(:disabled)') ?? [])
    ];
    if (items.length === 0) return;
    const idx = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = -1;
    if (e.key === 'ArrowDown') next = (idx + 1) % items.length;
    else if (e.key === 'ArrowUp') next = (idx - 1 + items.length) % items.length;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = items.length - 1;
    else if (e.key === 'Tab') {
      e.preventDefault();
      closeContextMenu();
      return;
    } else return;
    e.preventDefault();
    items[next]?.focus();
  }

  async function runContextAction(
    action: 'pin' | 'rename' | 'archive' | 'restore' | 'delete' | 'beside'
  ) {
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
    else {
      const idx = orderedChatIds.indexOf(chat.id);
      const nextId = orderedChatIds[idx + 1] ?? orderedChatIds[idx - 1];
      await store.deleteChat(chat.id);
      await tick();
      focusChat(nextId);
    }
  }
</script>
{#snippet chatRow(chat: Chat, archived: boolean)}
  {@const active = store.activeChatId === chat.id}
  {@const status = getChatStatus(chat.id)}
  {@const confirming = confirmingDeleteId === chat.id}
  {@const time = relativeTime(chat)}
  {@const unread = !active && store.isChatUnread(chat.id)}
  {@const attention = swarmStore.attentionCountForChat(chat.id)}
  {@const beside = store.splitChatId === chat.id}
  {@const hideStatusIndicators = !archived && groupBy === 'status'}
  <!-- Key/focus events are delegated from the row's buttons; the <li> itself is never focusable. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <li
    class="sb-item"
    class:active
    class:confirming
    class:moving={movingChatId === chat.id}
    data-chat-id={chat.id}
    onmouseleave={() => {
      if (confirming) confirmingDeleteId = null;
    }}
    onfocusout={(e) => disarmDeleteOnFocusOut(chat.id, e)}
    onkeydown={(e) => handleRowKeydown(chat, e)}
    oncontextmenu={(e) => handleRowContextMenu(chat, e)}
  >
    {#if renamingChatId === chat.id}
      <input
        use:focusAndSelect
        class="sb-rename-input"
        bind:value={renameDraft}
        aria-label="Rename chat"
        onblur={() => void finishRename(chat.id, true, false)}
        onkeydown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') void finishRename(chat.id, true, true);
          else if (e.key === 'Escape') {
            e.preventDefault();
            void finishRename(chat.id, false, true);
          }
        }}
      />
    {:else}
      <button
        type="button"
        class="sb-chat-btn"
        data-chat-id={chat.id}
        tabindex={tabStopId === chat.id ? 0 : -1}
        aria-current={active ? 'page' : undefined}
        aria-busy={status === 'running' ? 'true' : undefined}
        aria-describedby="sb-row-hint"
        onfocus={() => (focusedChatId = chat.id)}
        onclick={() => void withStatusMoveAnimation(chat, () => store.selectChat(chat.id))}
      >
        {#if !hideStatusIndicators && (status === 'running' || status === 'needs_input')}
          <ChatStatusIcon {status} seed={chat.id} size={15} class="sb-status-icon" />
        {/if}
        <span class="sb-chat-title" class:unread={unread && !hideStatusIndicators}>{chat.title}</span>
        {#if beside}
          <span class="sb-beside-badge" title="Open in split view">
            <Columns2 size={11} aria-hidden="true" />
            <span class="sr-only">, open beside</span>
          </span>
        {/if}
        {#if attention > 0}
          <span class="sb-attention" title={`${attention} clank ${attention === 1 ? 'member needs' : 'members need'} attention`}>
            <span aria-hidden="true">▲ {attention}</span>
            <span class="sr-only">, {attention} clank {attention === 1 ? 'member needs' : 'members need'} attention</span>
          </span>
        {/if}
        {#if unread && !hideStatusIndicators}
          <span class="sb-unread-dot" aria-hidden="true"></span>
          <span class="sr-only">, unread</span>
        {/if}
        {#if time}
          <time class="sb-chat-time" datetime={new Date(chatTime(chat)).toISOString()} title={time.full}>
            {time.short}
          </time>
        {/if}
      </button>
      <div class="sb-row-actions">
        {#if archived}
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title="Restore chat"
            aria-label={`Restore ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.unarchiveChat(chat.id);
            }}
          >
            <ArchiveRestore size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn danger"
            class:confirming
            tabindex="-1"
            title={confirming ? 'Click again to delete permanently' : 'Delete permanently'}
            aria-label={confirming
              ? `Confirm permanent delete of ${chat.title}`
              : `Delete ${chat.title} permanently`}
            onclick={(e) => {
              e.stopPropagation();
              void handlePermanentDelete(chat.id);
            }}
          >
            <Trash2 size={12} aria-hidden="true" />
            {#if confirming}
              <span class="sb-confirm-label" aria-hidden="true">Confirm?</span>
            {/if}
          </button>
        {:else}
          <button
            type="button"
            class="sb-mini-btn"
            class:on={beside}
            tabindex="-1"
            disabled={active}
            title={beside ? 'Close split view' : active ? 'Already open' : 'Open beside'}
            aria-label={beside ? `Close split view of ${chat.title}` : `Open ${chat.title} beside`}
            aria-pressed={beside}
            onclick={(e) => {
              e.stopPropagation();
              toggleOpenBeside(chat);
            }}
          >
            <Columns2 size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title={chat.pinned ? 'Unpin' : 'Pin'}
            aria-label={chat.pinned ? `Unpin ${chat.title}` : `Pin ${chat.title}`}
            aria-pressed={chat.pinned}
            onclick={(e) => {
              e.stopPropagation();
              void store.togglePinChat(chat.id);
            }}
          >
            <Pin size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title="Rename (F2)"
            aria-label={`Rename ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              startRename(chat);
            }}
          >
            <Pencil size={12} aria-hidden="true" />
          </button>
          <button
            type="button"
            class="sb-mini-btn"
            tabindex="-1"
            title="Archive"
            aria-label={`Archive ${chat.title}`}
            onclick={(e) => {
              e.stopPropagation();
              void store.archiveChat(chat.id);
            }}
          >
            <Archive size={12} aria-hidden="true" />
          </button>
        {/if}
      </div>
    {/if}
  </li>
{/snippet}

<!-- Both layers stay mounted so App's grid can cross-fade them; the hidden one is inert. -->
<!-- Tooltip handlers delegate pointer/focus from the rail's buttons; the aside itself is not interactive. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside
  class="sidebar rail"
  class:layer-hidden={!collapsed}
  inert={!collapsed}
  aria-label="Sidebar (collapsed)"
  onpointerover={showRailTip}
  onpointerout={hideRailTip}
  onfocusin={showRailTip}
  onfocusout={hideRailTip}
  onclick={() => (railTip = null)}
  onkeydown={(e) => {
    if (e.key === 'Escape') railTip = null;
  }}
>
  <div class="rail-group">
    <button
      type="button"
      class="sb-icon-btn"
      data-sidebar-toggle
      onclick={() => void toggleCollapsedFromButton()}
      data-tip={`Expand sidebar (${MOD}B)`}
      aria-label="Expand sidebar"
      aria-expanded="false"
    >
      <PanelLeftOpen size={16} aria-hidden="true" />
    </button>
    <button
      type="button"
      class="sb-icon-btn"
      onclick={() => store.newChat()}
      data-tip={`New chat (${MOD}N)`}
      aria-label="New chat"
      aria-keyshortcuts={IS_MAC ? 'Meta+N' : 'Control+N'}
    >
      <Plus size={16} aria-hidden="true" />
    </button>
    <button
      type="button"
      class="sb-icon-btn"
      onclick={() => (store.searchOpen = true)}
      data-tip={`Search chats (${MOD}K)`}
      aria-label="Search chats"
      aria-keyshortcuts={IS_MAC ? 'Meta+K' : 'Control+K'}
    >
      <Search size={15} aria-hidden="true" />
    </button>
    <button
      type="button"
      class="sb-icon-btn rail-team"
      class:active={teamView}
      aria-current={teamView ? 'page' : undefined}
      onclick={() => (teamView ? store.showChatWorkspace() : store.openTeam('all'))}
      data-tip={teamView ? 'Back to chat' : 'Bots'}
      aria-label={teamTabLabel}
    >
      <Users size={16} aria-hidden="true" />
      {#if teamStore.pendingCount > 0}
        <span class="rail-badge" aria-hidden="true">{teamStore.pendingCount}</span>
      {:else if teamUnread}
        <span class="rail-unread" aria-hidden="true"></span>
      {/if}
    </button>
  </div>

  {#if pinnedChats.length > 0}
    <ul class="rail-group rail-pins" role="list" aria-label="Pinned chats">
      {#each pinnedChats as chat (chat.id)}
        {@const railActive = !teamView && store.activeChatId === chat.id}
        {@const railUnread = !railActive && store.isChatUnread(chat.id)}
        {@const railAttention = swarmStore.attentionCountForChat(chat.id)}
        {@const railStatus = getChatStatus(chat.id)}
        <li>
          <button
            type="button"
            class="sb-icon-btn rail-chat"
            class:active={railActive}
            aria-current={railActive ? 'page' : undefined}
            aria-label={`${chat.title}${railUnread ? ', unread' : ''}${railAttention > 0 ? `, ${railAttention} clank members need attention` : ''}`}
            data-tip={chat.title}
            onclick={() => void store.selectChat(chat.id)}
          >
            {#if railStatus === 'running' || railStatus === 'needs_input'}
              <ChatStatusIcon status={railStatus} seed={chat.id} size={16} />
            {:else}
              <span class="rail-chat-initial" aria-hidden="true">
                {(chat.title || 'C').trim().charAt(0).toUpperCase()}
              </span>
            {/if}
            {#if railAttention > 0}
              <span class="rail-attention" aria-hidden="true">▲</span>
            {:else if railUnread}
              <span class="rail-unread" aria-hidden="true"></span>
            {/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}

  <div class="rail-group rail-footer">
    <button
      type="button"
      class="sb-icon-btn rail-settings"
      onclick={() => (store.settingsOpen = true)}
      aria-label={`Settings, ${providerLabel.toLowerCase()}`}
      aria-keyshortcuts={IS_MAC ? 'Meta+,' : 'Control+,'}
      data-tip={`Settings (${MOD},) · ${providerLabel}`}
    >
      <Settings size={16} aria-hidden="true" />
      <span class="status-dot rail-dot" class:online={store.anyProviderAvailable} aria-hidden="true"
      ></span>
    </button>
  </div>
</aside>

<aside class="sidebar full" class:layer-hidden={collapsed} inert={collapsed} aria-label="Sidebar">
  <div class="sb-top">
    <div
      bind:this={tablistEl}
      class="sb-tabs"
      role="tablist"
      aria-label="Sidebar sections"
    >
      {#each SIDEBAR_TABS as tab, idx (tab.id)}
        {@const selected = store.sidebarTab === tab.id}
        <button
          type="button"
          role="tab"
          id={`sidebar-tab-${tab.id}`}
          class="sb-tab"
          class:active={selected}
          aria-selected={selected}
          aria-controls={`sidebar-panel-${tab.id}`}
          aria-label={tab.id === 'team' ? teamTabLabel : undefined}
          tabindex={selected ? 0 : -1}
          onclick={() => selectSidebarTab(tab.id)}
          onkeydown={(e) => handleSidebarTabKeydown(e, idx)}
        >
          <span>{tab.label}</span>
        </button>
      {/each}
    </div>
    <button
      type="button"
      class="sb-icon-btn"
      data-sidebar-toggle
      onclick={() => void toggleCollapsedFromButton()}
      title={`Collapse sidebar (${MOD}B)`}
      aria-label="Collapse sidebar"
      aria-expanded="true"
    >
      <PanelLeftClose size={15} aria-hidden="true" />
    </button>
  </div>

  {#if store.sidebarTab === 'chats'}
  <div
    id="sidebar-panel-chats"
    class="sb-panel"
    role="tabpanel"
    aria-labelledby="sidebar-tab-chats"
  >
    <div class="sb-actions">
      <button
        type="button"
        class="sb-new-btn"
        onclick={() => store.newChat()}
        title={`New chat (${MOD}N)`}
        aria-keyshortcuts={IS_MAC ? 'Meta+N' : 'Control+N'}
      >
        <Plus size={14} aria-hidden="true" />
        <span>New chat</span>
      </button>
      <button
        type="button"
        class="sb-icon-btn"
        onclick={() => (store.searchOpen = true)}
        title={`Search chats (${MOD}K)`}
        aria-label="Search chats"
        aria-keyshortcuts={IS_MAC ? 'Meta+K' : 'Control+K'}
      >
        <Search size={15} aria-hidden="true" />
      </button>
    </div>

    <nav class="sb-scroll" aria-label="Chats" bind:this={scrollEl}>
      {#if hasRunning && !showArchived && groupBy !== 'status'}
        <section class="sb-section sb-running" aria-labelledby="sb-group-running">
          <div class="sb-section-hdr">
            <h2 class="sb-section-label" id="sb-group-running">
              Running <span class="sb-running-count">{store.runningChats.length}</span>
            </h2>
          </div>
          <ul class="sb-list" role="list">
            {#each store.runningChats as entry (entry.chat.id)}
              {@const runActive = !teamView && store.activeChatId === entry.chat.id}
              <li class="sb-item sb-running-item" class:active={runActive}>
                <button
                  type="button"
                  class="sb-chat-btn sb-running-btn"
                  aria-current={runActive ? 'page' : undefined}
                  aria-label={runningLabel(entry)}
                  onclick={() => void store.openChatFromNotification(entry.chat.id)}
                >
                  <ChatStatusIcon status={entry.status} seed={entry.chat.id} size={14} />
                  <span class="sb-running-text">
                    <span class="sb-chat-title">{entry.chat.title || 'New chat'}</span>
                    {#if entry.projectName}
                      <span class="sb-running-project">{entry.projectName}</span>
                    {/if}
                  </span>
                  {#if entry.startedAt}
                    <span class="sb-chat-time sb-running-elapsed" aria-hidden="true">
                      {formatElapsed(entry.startedAt)}
                    </span>
                  {/if}
                </button>
              </li>
            {/each}
          </ul>
        </section>
      {/if}

      {#if !showArchived}
        <div class="sb-list-tools">
          <div class="sb-group-toggle" role="group" aria-label="Group chats by">
            <button
              type="button"
              class="sb-filter-btn"
              class:active={groupBy === 'status'}
              aria-pressed={groupBy === 'status'}
              onclick={() => setGroupBy('status')}
            >
              Status
            </button>
            <button
              type="button"
              class="sb-filter-btn"
              class:active={groupBy === 'date'}
              aria-pressed={groupBy === 'date'}
              onclick={() => setGroupBy('date')}
            >
              Date
            </button>
            <button
              type="button"
              class="sb-filter-btn"
              class:active={groupBy === 'repo'}
              aria-pressed={groupBy === 'repo'}
              onclick={() => setGroupBy('repo')}
            >
              Repo
            </button>
          </div>
          {#if archivedChats.length > 0}
            <button
              type="button"
              class="sb-filter-btn"
              onclick={() => (showArchived = true)}
              title="View archived chats"
            >
              Archived ({archivedChats.length})
            </button>
          {/if}
        </div>
      {/if}

      {#if groups.length === 0}
        {#if showArchived}
          <div class="sb-empty">No archived chats</div>
        {:else}
          <div class="sb-empty sb-empty-start">
            <p class="sb-empty-title">Your chats will live here</p>
            <p class="sb-empty-hint">Start a conversation and it'll show up in this list.</p>
            <button
              type="button"
              class="sb-new-btn sb-empty-btn"
              onclick={() => store.newChat()}
              aria-keyshortcuts={IS_MAC ? 'Meta+N' : 'Control+N'}
            >
              <Plus size={14} aria-hidden="true" />
              <span>New chat</span>
            </button>
          </div>
        {/if}
      {/if}

      {#each groups as group (group.key)}
        <section
          class="sb-section"
          data-group-key={group.key}
          aria-labelledby={`sb-group-${group.key}`}
        >
          <div class="sb-section-hdr">
            {#if group.key === 'pinned'}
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
                    <span class="sb-running-count">{group.chats.length}</span>
                  {/if}
                </button>
              </h2>
            {:else}
              <h2 class="sb-section-label" id={`sb-group-${group.key}`}>
                {group.label}
                {#if group.count !== undefined}
                  <span class="sb-running-count">{group.count}</span>
                {/if}
              </h2>
            {/if}
            {#if group.key === 'archived'}
              <button
                type="button"
                class="sb-filter-btn active"
                onclick={() => (showArchived = false)}
              >
                Back
              </button>
            {/if}
          </div>
          <ul
            class="sb-list"
            role="list"
            id={group.key === 'pinned' ? 'sb-pinned-list' : undefined}
            hidden={group.key === 'pinned' && pinnedCollapsed}
          >
            {#each group.chats as chat (chat.id)}
              {@render chatRow(chat, group.key === 'archived')}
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
  {:else}
  <div
    id="sidebar-panel-team"
    class="sb-panel"
    role="tabpanel"
    aria-labelledby="sidebar-tab-team"
  >
    {#if teamStore.personas.length > 0}
      <div class="sb-pills" role="group" aria-label="Filter bots">
        {#each visibleBotFilters as filter (filter.id)}
          <button
            type="button"
            class="sb-pill"
            class:on={botFilter === filter.id}
            aria-pressed={botFilter === filter.id}
            onclick={() => (botFilter = filter.id)}
          >
            {filter.label}
          </button>
        {/each}
      </div>
    {/if}

    <nav class="sb-scroll" aria-label="Bots">
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <ul class="sb-list" role="list" bind:this={teamListEl} onkeydown={handleTeamListKeydown}>
        <li class="sb-item" class:active={teamView && !teamStore.builderVisible && teamStore.selectedPersona === 'all'}>
          <button
            type="button"
            class="sb-team-btn"
            tabindex={teamTabStopId === 'all' ? 0 : -1}
            onfocus={() => (focusedTeamId = 'all')}
            aria-current={teamView && !teamStore.builderVisible && teamStore.selectedPersona === 'all' ? 'page' : undefined}
            aria-label={`All Bots, ${teamStore.personas.length} ${teamStore.personas.length === 1 ? 'bot' : 'bots'}${teamStore.pendingCount > 0 ? `, ${teamStore.pendingCount} pending` : ''}`}
            onclick={() => store.openTeam('all')}
          >
            <span class="sb-team-avatar all" aria-hidden="true">
              <Users size={13} />
            </span>
            <span class="sb-team-text">
              <span class="sb-team-name">All Bots</span>
              <span class="sb-team-role">
                {teamStore.personas.length}
                {teamStore.personas.length === 1 ? 'bot' : 'bots'}
              </span>
            </span>
            {#if teamStore.pendingCount > 0}
              <span class="sb-count" aria-hidden="true">{teamStore.pendingCount}</span>
            {/if}
          </button>
        </li>

        {#each filteredPersonas as persona (persona.id)}
          {@const running = teamStore.isPersonaRunning(persona.id)}
          {@const health = personaHealth(persona, running)}
          {@const pending = teamStore.pendingCountByPersona(persona.id)}
          {@const selected = teamView && teamStore.selectedPersona === persona.id}
          {@const runtimeLabel = personaRuntimeLabel(persona, store.agents)}
          {@const unreadCount = teamView ? 0 : teamStore.unreadCountByPersona(persona.id)}
          <li class="sb-item" class:active={selected} class:off={!persona.enabled}>
            <button
              type="button"
              class="sb-team-btn"
              tabindex={teamTabStopId === persona.id ? 0 : -1}
              onfocus={() => (focusedTeamId = persona.id)}
              aria-current={selected ? 'page' : undefined}
              aria-label={`${persona.name}, ${persona.role}, ${personaRuntimeDescription(persona, store.agents)}, ${PERSONA_HEALTH_LABELS[health]}${pending > 0 ? `, ${pending} pending` : ''}${unreadCount > 0 ? `, ${unreadCount} unread` : ''}`}
              title={persona.lastError ? `Last run failed: ${persona.lastError}` : undefined}
              onclick={() => store.openTeam(persona.id)}
            >
              <span class="sb-team-avatar" aria-hidden="true">
                <RobotAvatar
                  avatar={persona.avatar}
                  personaId={persona.id}
                  name={persona.name}
                  initials={persona.initials}
                  accent={persona.accent}
                  size={26}
                  rounded="rounded"
                />
                <span class="sb-team-dot" data-health={health}></span>
              </span>
              <span class="sb-team-text">
                <span class="sb-team-name-row">
                  <span class="sb-team-name">{persona.name}</span>
                  <span class="sb-runtime" data-runtime={persona.runtime} aria-hidden="true">
                    {runtimeLabel}
                  </span>
                </span>
                <span class="sb-team-role">{persona.role}</span>
              </span>
              {#if unreadCount > 0}
                <span class="sb-unread-count" aria-hidden="true" title={`${unreadCount} unread`}>{unreadCount}</span>
              {/if}
              {#if pending > 0}
                <span class="sb-count" aria-hidden="true">{pending}</span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>

      {#if teamStore.personas.length === 0}
        <div class="sb-empty">
          {#if teamStore.isLoading}
            Loading bots…
          {:else if teamStore.connectionStatus === 'error'}
            Bot brain unreachable
          {:else}
            No bots yet — chat to create one
          {/if}
        </div>
      {:else if filteredPersonas.length === 0}
        <div class="sb-empty">No bots match this filter</div>
      {/if}
    </nav>

    <div class="sb-team-actions">
      <div class="sb-team-action-row">
        <button
          type="button"
          class="sb-new-btn"
          class:active={teamView && teamStore.builderVisible}
          aria-current={teamView && teamStore.builderVisible ? 'page' : undefined}
          onclick={() => store.openTeamBuilder()}
          title="Create a new bot in chat"
        >
          <UserPlus size={14} aria-hidden="true" />
          <span>New bot</span>
        </button>
        <button
          type="button"
          class="sb-new-btn"
          onclick={() => void runTeamCheck()}
          disabled={teamStore.isAnyRunning || teamStore.personas.length === 0}
          aria-busy={teamStore.isAnyRunning}
          title="Run a check for all enabled bots"
        >
          {#if teamStore.isAnyRunning}
            <span class="sb-spinner" aria-hidden="true"></span>
            <span>Checking…</span>
          {:else}
            <Play size={12} aria-hidden="true" />
            <span>Run Check</span>
          {/if}
        </button>
      </div>
      <button
        type="button"
        class="sb-brain-pill"
        data-tone={brainTone}
        onclick={openBrainSettings}
        aria-label={`Bot brain: ${isRemoteBrain ? 'Cloud Brain' : 'Local'}, ${teamStore.connectionStatus}. Open brain settings`}
        title={isRemoteBrain && teamStore.brainConfig.remoteUrl
          ? teamStore.brainConfig.remoteUrl
          : 'Bots run locally'}
      >
        <span class="sb-brain-dot" aria-hidden="true"></span>
        {#if isRemoteBrain}
          <Cloud size={12} aria-hidden="true" />
        {:else}
          <Laptop size={12} aria-hidden="true" />
        {/if}
        <span>{isRemoteBrain ? 'Cloud Brain' : 'Local'}</span>
        <span class="sb-brain-status">{teamStore.connectionStatus}</span>
      </button>
    </div>
  </div>
  {/if}

  <div class="sb-footer">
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
        <span class="status-dot" class:online={store.anyProviderAvailable} aria-hidden="true"></span>
        <span class="sb-status-text">{store.anyProviderAvailable ? 'Connected' : 'Setup needed'}</span>
      </span>
    </button>
  </div>
</aside>

{#if railTip && collapsed}
  <div
    class="sb-rail-tip"
    aria-hidden="true"
    style:left={`${railTip.x}px`}
    style:top={`${railTip.y}px`}
  >
    {railTip.text}
  </div>
{/if}

{#if ctxMenu && ctxChat}
  <div
    bind:this={ctxMenuEl}
    class="sb-ctx-menu"
    role="menu"
    tabindex="-1"
    aria-label={`Actions for ${ctxChat.title}`}
    style:left={`${ctxMenu.x}px`}
    style:top={`${ctxMenu.y}px`}
    onkeydown={handleContextMenuKeydown}
  >
    {#if ctxChat.archived}
      <button type="button" role="menuitem" class="sb-ctx-item" onclick={() => void runContextAction('restore')}>
        <ArchiveRestore size={13} aria-hidden="true" />
        <span>Restore</span>
      </button>
    {:else}
      <button
        type="button"
        role="menuitem"
        class="sb-ctx-item"
        disabled={store.activeChatId === ctxChat.id}
        onclick={() => void runContextAction('beside')}
      >
        <Columns2 size={13} aria-hidden="true" />
        <span>
          {store.splitChatId === ctxChat.id
            ? 'Close split view'
            : store.activeChatId === ctxChat.id
              ? 'Open beside (already open)'
              : 'Open beside'}
        </span>
      </button>
      <button type="button" role="menuitem" class="sb-ctx-item" onclick={() => void runContextAction('pin')}>
        <Pin size={13} aria-hidden="true" />
        <span>{ctxChat.pinned ? 'Unpin' : 'Pin'}</span>
      </button>
      <button type="button" role="menuitem" class="sb-ctx-item" onclick={() => void runContextAction('rename')}>
        <Pencil size={13} aria-hidden="true" />
        <span>Rename</span>
        <kbd class="sb-ctx-kbd">F2</kbd>
      </button>
      <button type="button" role="menuitem" class="sb-ctx-item" onclick={() => void runContextAction('archive')}>
        <Archive size={13} aria-hidden="true" />
        <span>Archive</span>
      </button>
    {/if}
    <div class="sb-ctx-sep" role="separator"></div>
    <button
      type="button"
      role="menuitem"
      class="sb-ctx-item danger"
      class:confirming={ctxMenu.confirmingDelete}
      onclick={() => void runContextAction('delete')}
    >
      <Trash2 size={13} aria-hidden="true" />
      <span>{ctxMenu.confirmingDelete ? 'Click again to delete permanently' : 'Delete…'}</span>
    </button>
  </div>
{/if}

<style>
  /* Both layers are absolutely stacked inside App's clipping .sidebar-slot; the full layer keeps its
     own width during collapse so the grid track shrinking never reflows (squashes) its content. */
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
  }

  .sidebar.full.layer-hidden {
    transform: translateX(-16px);
  }

  @media (prefers-reduced-motion: reduce) {
    .sidebar {
      transition: none;
    }
  }

  .sidebar.rail {
    width: 52px;
    padding: 4px 6px 10px;
    align-items: center;
    justify-content: space-between;
  }

  .rail-group {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }

  .rail-pins {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-top: 6px;
    border-top: 1px solid var(--border-subtle);
  }

  .rail .sb-icon-btn {
    width: 34px;
    height: 34px;
  }

  .rail-chat.active {
    background: var(--bg-selected);
    color: var(--text-strong);
  }

  .rail-settings {
    position: relative;
  }

  .rail-dot {
    position: absolute;
    right: 6px;
    bottom: 6px;
    margin: 0;
    box-shadow: 0 0 0 2px var(--bg-sidebar);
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
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px;
    padding: 2px;
    border-radius: 8px;
    background: var(--sidebar-row-hover);
    border: 1px solid var(--border-subtle);
  }

  .sb-tab {
    position: relative;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--text-secondary);
    font-size: 12px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 120ms ease, color 120ms ease, box-shadow 120ms ease;
  }

  .sb-tab:hover {
    color: var(--text-primary);
  }

  .sb-tab.active {
    background: var(--bg-surface);
    color: var(--text-strong);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  }

  .sb-tab:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-count {
    min-width: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-text);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 16px;
    text-align: center;
    font-variant-numeric: tabular-nums;
    box-sizing: border-box;
  }

  .sb-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .sb-pills {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 0 2px;
  }

  .sb-pill {
    height: 22px;
    padding: 0 8px;
    display: inline-flex;
    align-items: center;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-muted);
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    transition: color 120ms ease, border-color 120ms ease, background-color 120ms ease;
  }

  .sb-pill:hover {
    color: var(--text-primary);
    border-color: var(--border-medium);
  }

  .sb-pill.on {
    color: var(--text-strong);
    background: var(--bg-surface-active);
    border-color: var(--border-medium);
  }

  .sb-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 2px;
  }

  .sb-team-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 8px;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .sb-team-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .sb-team-avatar {
    position: relative;
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    border-radius: 7px;
    color: #ffffff;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .sb-team-avatar.all {
    background: var(--accent-soft);
    color: var(--accent-text);
    border: 1px solid var(--accent-border);
    box-sizing: border-box;
  }

  .sb-item.off .sb-team-avatar {
    opacity: 0.5;
  }

  .sb-team-dot {
    --health: var(--success);
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--health);
    border: 2px solid var(--bg-sidebar);
  }

  .sb-item.active .sb-team-dot {
    border-color: var(--bg-selected);
  }

  .sb-team-dot[data-health='idle'] {
    --health: var(--warning);
  }

  .sb-team-dot[data-health='off'] {
    --health: var(--text-muted);
  }

  .sb-team-dot[data-health='error'] {
    --health: var(--danger);
  }

  .sb-team-dot[data-health='running'] {
    --health: var(--accent-color);
    animation: sb-pulse 1.2s ease-in-out infinite;
  }

  .sb-team-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .sb-team-name-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .sb-team-name {
    min-width: 0;
    font-size: 13px;
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-team-role {
    font-size: 11px;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-runtime {
    flex-shrink: 0;
    max-width: 80px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 9.5px;
    font-weight: 600;
    line-height: 15px;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    background: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-runtime[data-runtime='acp'] {
    color: var(--accent-text);
    border-color: var(--accent-border);
    background: var(--accent-soft);
  }

  .sb-runtime[data-runtime='cursor'] {
    color: var(--warning);
    border-color: var(--warning-border);
    background: var(--warning-soft);
  }

  .sb-team-actions {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 0 2px;
  }

  .sb-team-action-row {
    display: flex;
    gap: 6px;
  }

  .sb-new-btn:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .sb-spinner {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1.5px solid currentColor;
    border-right-color: transparent;
    animation: sb-spin 0.8s linear infinite;
  }

  .sb-brain-pill {
    --tone: var(--success);
    align-self: flex-start;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 24px;
    padding: 0 9px 0 8px;
    border-radius: 999px;
    border: 1px solid var(--border-subtle);
    background: transparent;
    color: var(--text-secondary);
    font-size: 11.5px;
    font-weight: 500;
    cursor: pointer;
  }

  .sb-brain-pill[data-tone='warn'] {
    --tone: var(--warning);
  }

  .sb-brain-pill[data-tone='bad'] {
    --tone: var(--danger);
  }

  .sb-brain-pill:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-brain-pill:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-brain-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--tone);
  }

  .sb-brain-status {
    color: var(--text-muted);
  }

  .rail-team {
    position: relative;
  }

  .rail-team.active {
    background: var(--bg-selected);
    color: var(--text-strong);
  }

  .rail-badge {
    position: absolute;
    top: 2px;
    right: 1px;
    min-width: 15px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--accent-color);
    color: var(--text-on-accent);
    font-size: 9.5px;
    font-weight: 700;
    line-height: 15px;
    text-align: center;
    box-shadow: 0 0 0 2px var(--bg-sidebar);
    box-sizing: border-box;
  }

  .rail-unread {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--unread-dot);
    box-shadow: 0 0 0 2px var(--bg-sidebar);
  }

  .rail-chat {
    position: relative;
  }

  .rail-chat-initial {
    font-size: 12px;
    font-weight: 600;
    line-height: 1;
    color: var(--text-secondary);
  }

  .rail-chat.active .rail-chat-initial,
  .rail-chat:hover .rail-chat-initial {
    color: var(--text-primary);
  }

  .rail-attention {
    position: absolute;
    top: 2px;
    right: 2px;
    font-size: 9px;
    line-height: 1;
    color: var(--warning);
    text-shadow: 0 0 2px var(--bg-sidebar);
  }

  @keyframes sb-pulse {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.35;
    }
  }

  @keyframes sb-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sb-team-dot[data-health='running'],
    .sb-spinner {
      animation: none;
    }
  }

  .sb-icon-btn {
    width: 28px;
    height: 28px;
    border-radius: 7px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .sb-icon-btn:hover {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-icon-btn:focus-visible,
  .sb-new-btn:focus-visible,
  .sb-settings-btn:focus-visible,
  .sb-filter-btn:focus-visible,
  .sb-mini-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: 1px;
  }

  .sb-chat-btn:focus-visible {
    outline: 2px solid var(--focus-ring);
    outline-offset: -2px;
  }

  .sb-new-btn {
    flex: 1;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: 30px;
    padding: 0 10px;
    border-radius: 7px;
    border: 1px solid var(--border-subtle);
    background: var(--bg-surface);
    color: var(--text-primary);
    font-size: 12.5px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    cursor: pointer;
  }

  .sb-new-btn:hover {
    background: var(--bg-surface-hover);
  }

  .sb-scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding-right: 2px;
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

  .sb-list-tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 6px;
    padding: 0 4px;
    margin-bottom: -8px;
  }

  .sb-group-toggle {
    display: inline-flex;
    gap: 2px;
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

  .sb-attention {
    flex: none;
    font-size: 10.5px;
    font-weight: 700;
    color: var(--warning);
    font-variant-numeric: tabular-nums;
    text-transform: none;
    letter-spacing: 0;
  }

  .sb-unread-dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--unread-dot);
  }

  .sb-chat-title.unread {
    font-weight: 600;
    color: var(--text-strong);
  }

  .sb-unread-count {
    flex: none;
    min-width: 16px;
    padding: 0 5px;
    border-radius: 999px;
    background: var(--unread-dot);
    color: var(--text-on-accent);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 16px;
    text-align: center;
    font-variant-numeric: tabular-nums;
    box-sizing: border-box;
  }

  .sb-ctx-menu {
    position: fixed;
    z-index: var(--z-dropdown);
    min-width: 180px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 1px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-pop);
    animation: sb-ctx-in var(--motion-fast) var(--ease-out);
  }

  .sb-ctx-menu:focus {
    outline: none;
  }

  .sb-ctx-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    color: var(--text-primary);
    font-size: var(--text-sm);
    text-align: left;
  }

  .sb-ctx-item:hover,
  .sb-ctx-item:focus-visible {
    background: var(--bg-surface-hover);
    outline: none;
  }

  .sb-ctx-item:focus-visible {
    box-shadow: inset 0 0 0 2px var(--focus-ring);
  }

  .sb-ctx-item:disabled {
    color: var(--text-muted);
    cursor: default;
    background: transparent;
  }

  .sb-ctx-item.danger {
    color: var(--danger);
  }

  .sb-ctx-item.danger.confirming {
    background: var(--danger-fill);
    color: var(--text-on-danger);
  }

  .sb-ctx-kbd {
    margin-left: auto;
    font-family: var(--font-sans);
    font-size: var(--text-2xs);
    color: var(--text-muted);
  }

  .sb-ctx-sep {
    height: 1px;
    margin: 3px 4px;
    background: var(--border-subtle);
  }

  @keyframes sb-ctx-in {
    from {
      opacity: 0;
      transform: scale(0.98);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }

  .sb-section-label {
    margin: 0;
    font-size: 11px;
    font-weight: 600;
    color: var(--text-muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }

  .sb-filter-btn {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-secondary);
    padding: 1px 6px;
    border-radius: 5px;
    background: transparent;
    transition: background-color 120ms ease, color 120ms ease;
  }

  .sb-filter-btn:hover,
  .sb-filter-btn.active {
    background: var(--sidebar-row-hover);
    color: var(--text-primary);
  }

  .sb-empty {
    font-size: 12px;
    color: var(--text-muted);
    padding: 6px 8px;
  }

  .sb-empty-start {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 18px 10px;
  }

  .sb-empty-title {
    margin: 0;
    font-size: var(--text-ui, 13.5px);
    font-weight: 500;
    color: var(--text-secondary);
  }

  .sb-empty-hint {
    margin: 0 0 8px;
    font-size: 12px;
    line-height: 1.45;
    color: var(--text-muted);
  }

  .sb-empty-btn {
    flex: none;
  }

  .sb-section-toggle :global(.sb-chevron) {
    flex: none;
    transition: transform var(--dur-base, 180ms) var(--ease-in-out);
  }

  .sb-section-toggle :global(.sb-chevron.collapsed) {
    transform: rotate(-90deg);
  }

  .sb-running-count {
    margin-left: 2px;
    font-weight: 500;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0;
  }

  .sb-running-text {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 6px;
  }

  .sb-running-text .sb-chat-title {
    flex: 0 1 auto;
  }

  .sb-running-project {
    flex: 0 10 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
    color: var(--text-muted);
  }

  .sb-running-elapsed {
    min-width: 4ch;
    text-align: right;
  }

  .sb-beside-badge {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 16px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent-text);
  }

  .sb-rail-tip {
    position: fixed;
    z-index: var(--z-popover);
    transform: translateY(-50%);
    max-width: 240px;
    padding: 4px 8px;
    border-radius: var(--radius-sm, 6px);
    background: var(--bg-elevated);
    border: 1px solid var(--border-medium);
    box-shadow: var(--shadow-pop);
    color: var(--text-strong);
    font-size: 12px;
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    pointer-events: none;
    animation: sb-tip-in var(--motion-fast, 120ms) var(--ease-out);
  }

  @keyframes sb-tip-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sb-section-toggle :global(.sb-chevron),
    .sb-rail-tip {
      transition: none;
      animation: none;
    }
  }

  .sb-list[hidden] {
    display: none;
  }

  .sb-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .sb-item {
    --sb-row-bg: var(--bg-sidebar);
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-md, 8px);
  }

  .sb-item:hover,
  .sb-item:focus-within {
    --sb-row-bg: var(--sidebar-row-hover);
    background: var(--sidebar-row-hover);
  }

  .sb-item.active {
    --sb-row-bg: var(--bg-selected);
    background: var(--bg-selected);
  }

  .sb-item.moving {
    z-index: 3;
    will-change: transform;
  }

  .sb-chat-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: var(--row-h, 32px);
    padding: 4px 8px;
    border: none;
    border-radius: var(--radius-md, 8px);
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-ui, 13.5px);
    text-align: left;
    cursor: pointer;
  }

  .sb-chat-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sb-chat-time {
    flex: none;
    font-size: 11px;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  /* Ready robots stay quiet in the list and perk up on hover / the active row. */
  .sb-chat-btn :global(.sb-status-icon.ready) {
    opacity: 0.7;
    transition: opacity 0.16s ease, color 0.16s ease;
  }

  .sb-item:hover :global(.sb-status-icon.ready),
  .sb-item:has(:focus-visible) :global(.sb-status-icon.ready),
  .sb-item.active :global(.sb-status-icon.ready) {
    opacity: 1;
    color: var(--text-primary);
  }

  /* Overlay instead of display:none so revealing actions never shrinks/re-ellipsizes the title. */
  .sb-row-actions {
    position: absolute;
    top: 0;
    right: 0;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 4px 0 28px;
    border-radius: 0 var(--radius-md, 8px) var(--radius-md, 8px) 0;
    /* Opaque base under the translucent hover tint so the time label underneath is fully covered. */
    background:
      linear-gradient(to left, var(--sb-row-bg) 70%, transparent),
      linear-gradient(to left, var(--bg-sidebar) 70%, transparent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 100ms ease;
  }

  .sb-item:hover .sb-row-actions,
  .sb-item:focus-within .sb-row-actions,
  .sb-item.confirming .sb-row-actions {
    opacity: 1;
    pointer-events: auto;
  }

  .sb-mini-btn {
    width: 22px;
    height: 22px;
    border-radius: 5px;
    border: none;
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .sb-mini-btn:hover {
    background: var(--bg-surface-hover);
    color: var(--text-primary);
  }

  .sb-mini-btn.on {
    color: var(--accent-text);
  }

  .sb-mini-btn:disabled {
    opacity: 0.4;
    cursor: default;
    background: transparent;
  }

  .sb-mini-btn.danger:hover {
    color: var(--danger);
  }

  .sb-mini-btn.danger.confirming {
    width: auto;
    gap: 4px;
    padding: 0 6px;
    background: var(--danger-fill);
    color: var(--text-on-danger);
  }

  .sb-confirm-label {
    font-size: 11px;
    font-weight: 600;
  }

  .sb-rename-input {
    width: 100%;
    padding: 5px 8px;
    margin: 2px 4px;
    border-radius: 6px;
    background: var(--bg-surface);
    border: 1px solid var(--accent-border);
    color: var(--text-primary);
    font-size: 13px;
  }

  .sb-footer {
    border-top: 1px solid var(--border-subtle);
    padding-top: 8px;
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

  .sb-status-chip {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 7px;
    border-radius: 999px;
    border: 1px solid var(--warning-border);
    background: var(--warning-soft);
    color: var(--warning);
    font-size: 11px;
    font-weight: 500;
    white-space: nowrap;
  }

  .sb-status-chip.online {
    border-color: transparent;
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

  .status-dot.online {
    background: var(--success);
  }
</style>
